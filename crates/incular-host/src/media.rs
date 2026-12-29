//! What the shells' media players share: `AVPlayer`, which iOS and macOS have
//! in common, the way of events from the threads of the other systems' players
//! to the controllers, and files for players that read no memory.

#[cfg(any(target_os = "macos", target_os = "ios"))]
mod apple;
#[cfg(any(target_os = "macos", target_os = "ios"))]
pub use apple::install_media_player;

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    fs::{File, OpenOptions},
    io::{self, Write as _},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use incular_runtime::UiDispatcher;
#[cfg(unix)]
use incular_wgpu::{
    GpuDevice, GpuTexture, GpuTextureError, TextureAlpha,
    wgpu::{
        Extent3d, Origin3d, TexelCopyBufferLayout, TexelCopyTextureInfo, TextureAspect,
        TextureDescriptor, TextureDimension, TextureFormat, TextureUsages,
    },
};
use incular_widgets::{MediaEvent, MediaEvents};

thread_local! {
    static NEXT_ID: Cell<u64> = const { Cell::new(0) };
    static LIVE: RefCell<BTreeMap<u64, MediaEvents>> = const { RefCell::new(BTreeMap::new()) };
}

/// Keeps a controller reachable from other threads. Events that arrive after
/// it is dropped go nowhere.
#[derive(Debug)]
pub struct MediaLink(u64);

impl MediaLink {
    /// Connects `events` with a sender for other threads, whose events
    /// `dispatcher` delivers on this one.
    #[must_use]
    pub fn new(events: MediaEvents, dispatcher: UiDispatcher) -> (Self, MediaEventSender) {
        let id = NEXT_ID.replace(NEXT_ID.get() + 1);
        LIVE.with_borrow_mut(|live| live.insert(id, events));
        (Self(id), MediaEventSender { id, dispatcher })
    }
}

impl Drop for MediaLink {
    fn drop(&mut self) {
        // Not when the thread ends, which has dropped the map by then.
        let _ = LIVE.try_with(|live| live.borrow_mut().remove(&self.0));
    }
}

/// [`MediaEvents`] for the threads of a player.
#[derive(Clone)]
pub struct MediaEventSender {
    id: u64,
    dispatcher: UiDispatcher,
}

impl MediaEventSender {
    /// Reports `event` on the controller's thread, soon and in order.
    pub fn send(&self, event: MediaEvent) {
        let id = self.id;
        self.dispatcher.dispatch(move |_| {
            // Listeners may do anything, also drop this player.
            let events = LIVE.with_borrow(|live| live.get(&id).cloned());
            if let Some(events) = events {
                events.send(event);
            }
        });
    }
}

impl std::fmt::Debug for MediaEventSender {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("MediaEventSender")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

/// The bytes of a [`MediaSource::Bytes`](incular_widgets::MediaSource::Bytes)
/// in a temporary file, which is deleted with this.
#[derive(Debug)]
pub struct MediaFile(PathBuf);

impl MediaFile {
    /// # Errors
    ///
    /// The file cannot be written.
    pub fn new(bytes: &[u8]) -> io::Result<Self> {
        static COUNT: AtomicU64 = AtomicU64::new(0);
        loop {
            let name = format!(
                "incular-{}-{}.{}",
                std::process::id(),
                COUNT.fetch_add(1, Ordering::Relaxed),
                extension(bytes)
            );
            let path = std::env::temp_dir().join(name);
            // Never through a file or link that is there already, which may be
            // someone else's.
            let mut file = match create_new(&path) {
                Ok(file) => file,
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            };
            let this = Self(path);
            file.write_all(bytes)?;
            return Ok(this);
        }
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for MediaFile {
    fn drop(&mut self) {
        // The system clears what is left.
        let _ = std::fs::remove_file(&self.0);
    }
}

fn create_new(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

/// The usual ending for these contents, which some players go by.
fn extension(bytes: &[u8]) -> &'static str {
    match bytes {
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'A',
            b'V',
            b'E',
            ..,
        ] => "wav",
        [b'O', b'g', b'g', b'S', ..] => "ogg",
        [b'f', b'L', b'a', b'C', ..] => "flac",
        [_, _, _, _, b'f', b't', b'y', b'p', b'M', b'4', b'A', ..] => "m4a",
        [_, _, _, _, b'f', b't', b'y', b'p', b'q', b't', ..] => "mov",
        [_, _, _, _, b'f', b't', b'y', b'p', ..] => "mp4",
        [0x1a, 0x45, 0xdf, 0xa3, ..] => "webm",
        [b'F', b'O', b'R', b'M', ..] => "aiff",
        // The layer bits of an ADTS header are zero, unlike MPEG audio's.
        [0xff, second, ..] if second & 0xf6 == 0xf0 => "aac",
        _ => "mp3",
    }
}

/// Copies a frame from the CPU into `kept`, or a new texture if that has
/// another size. The rows of `pixels` are `stride` bytes apart.
///
/// # Errors
///
/// The GPU refused the texture.
#[cfg(unix)]
pub fn upload_frame(
    gpu: &GpuDevice,
    kept: Option<GpuTexture>,
    (width, height): (u32, u32),
    format: TextureFormat,
    stride: u32,
    pixels: &[u8],
) -> Result<GpuTexture, GpuTextureError> {
    let size = Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    let fits = |old: &GpuTexture| old.gpu() == gpu && old.texture().size() == size;
    let texture = match kept.filter(fits) {
        Some(texture) => texture,
        None => gpu
            .create_texture(&TextureDescriptor {
                label: Some("incular video"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format,
                usage: TextureUsages::COPY_DST | TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })?
            .with_alpha(TextureAlpha::Opaque),
    };
    gpu.queue().write_texture(
        TexelCopyTextureInfo {
            texture: texture.texture(),
            mip_level: 0,
            origin: Origin3d::ZERO,
            aspect: TextureAspect::All,
        },
        pixels,
        TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(stride),
            rows_per_image: None,
        },
        size,
    );
    Ok(texture)
}
