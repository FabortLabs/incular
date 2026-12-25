//! `VideoPlayerController`'s videos, played by the ExoPlayers of Kotlin's
//! `dev.incular.video.VideoPlayers`.
//!
//! Kotlin draws each frame into a surface of an [`ImageReader`] made here. The
//! renderer takes the newest image when it draws, on its own thread, and shows
//! the hardware buffer in it without copying.

use super::{
    java::{self, Arg, JavaClass},
    with_shell,
};
use incular_core::Size;
use incular_platform::PhysicalSize;
use incular_wgpu::{
    GpuDevice, GpuTexture, GpuTextureSource, TextureAlpha, external_texture,
    wgpu::{
        Extent3d, Origin3d, TexelCopyBufferLayout, TexelCopyTextureInfo, TextureAspect,
        TextureDescriptor, TextureDimension, TextureFormat, TextureUsages,
    },
};
use incular_widgets::{
    DurationRange, VideoEvent, VideoEvents, VideoFormat, VideoPicture, VideoPlayerBackend,
    VideoPlayerError, VideoPlayerPlatform, VideoPlayerRequest, VideoSource,
};
use jni_sys::{JNIEnv, jclass, jint, jlong, jstring};
use ndk::{
    hardware_buffer::HardwareBufferUsage,
    media::image_reader::{AcquireResult, Image, ImageFormat, ImageReader},
};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    ffi::{CStr, c_void},
    rc::Rc,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

static PLAYERS: JavaClass = JavaClass::new();

/// Registers the natives of `VideoPlayers`; false when the class is missing.
///
/// # Safety
///
/// `env` is the calling thread's environment, inside `JNI_OnLoad`.
pub(super) unsafe fn register(env: *mut JNIEnv) -> bool {
    let methods = [java::method(
        c"nativeEvent",
        c"(JIJIILjava/lang/String;)V",
        native_event as *mut c_void,
    )];
    // SAFETY: guaranteed by the caller; the signature is `native_event`'s.
    unsafe { PLAYERS.load(env, c"dev/incular/video/VideoPlayers", &methods) }
}

pub(super) fn install() {
    incular_widgets::internal::install_video_player_platform(Rc::new(ExoPlayers));
}

thread_local! {
    static NEXT_ID: Cell<i64> = const { Cell::new(1) };
    static LIVE: RefCell<BTreeMap<i64, Live>> = const { RefCell::new(BTreeMap::new()) };
}

/// What the events of a player need.
#[derive(Clone)]
struct Live {
    events: VideoEvents,
    frames: Frames,
    size: Rc<Cell<Size>>,
}

struct ExoPlayers;

impl VideoPlayerPlatform for ExoPlayers {
    fn create(
        &self,
        request: &VideoPlayerRequest,
        events: VideoEvents,
    ) -> Result<Box<dyn VideoPlayerBackend>, VideoPlayerError> {
        let uri = match &request.source {
            VideoSource::Network(uri) | VideoSource::ContentUri(uri) => uri.clone(),
            // ExoPlayer takes a bare path for a file, whatever is in it.
            VideoSource::File(path) => path.to_string_lossy().into_owned(),
        };
        let mut headers = String::new();
        for text in request.http_headers.iter().flat_map(|(k, v)| [k, v]) {
            if text.contains(['\n', '\r']) {
                return Err(VideoPlayerError::Playback(
                    "a line break in an HTTP header".into(),
                ));
            }
            if !headers.is_empty() {
                headers.push('\n');
            }
            headers.push_str(text);
        }
        let mime_type = match request.format_hint {
            Some(VideoFormat::Dash) => Some("application/dash+xml"),
            Some(VideoFormat::Hls) => Some("application/x-mpegURL"),
            Some(VideoFormat::SmoothStreaming) => Some("application/vnd.ms-sstr+xml"),
            Some(VideoFormat::Other) | None => None,
        };
        let id = NEXT_ID.replace(NEXT_ID.get() + 1);
        let frames = Frames::default();
        LIVE.with_borrow_mut(|live| {
            live.insert(
                id,
                Live {
                    events,
                    frames: frames.clone(),
                    size: Rc::default(),
                },
            )
        });
        PLAYERS.call_void(
            c"create",
            c"(Landroid/content/Context;JLjava/lang/String;Ljava/lang/String;Ljava/lang/String;Z)V",
            &[
                Arg::Object(ndk_context::android_context().context().cast()),
                Arg::Long(id),
                Arg::Str(&uri),
                Arg::Str(&headers),
                Arg::OptionalStr(mime_type),
                Arg::Bool(request.options.mix_with_others),
            ],
        );
        Ok(Box::new(Player { id, frames }))
    }
}

struct Player {
    id: i64,
    frames: Frames,
}

impl Player {
    fn call(&self, name: &CStr) {
        PLAYERS.call_void(name, c"(J)V", &[Arg::Long(self.id)]);
    }
}

impl VideoPlayerBackend for Player {
    fn picture(&self) -> VideoPicture {
        VideoPicture::Texture(external_texture(self.frames.clone()))
    }

    fn play(&self) {
        self.call(c"play");
    }

    fn pause(&self) {
        self.call(c"pause");
    }

    fn seek_to(&self, position: Duration) {
        let position = i64::try_from(position.as_millis()).unwrap_or(i64::MAX);
        PLAYERS.call_void(
            c"seekTo",
            c"(JJ)V",
            &[Arg::Long(self.id), Arg::Long(position)],
        );
    }

    fn set_looping(&self, looping: bool) {
        PLAYERS.call_void(
            c"setLooping",
            c"(JZ)V",
            &[Arg::Long(self.id), Arg::Bool(looping)],
        );
    }

    fn set_volume(&self, volume: f32) {
        PLAYERS.call_void(
            c"setVolume",
            c"(JF)V",
            &[Arg::Long(self.id), Arg::Float(volume)],
        );
    }

    fn set_playback_speed(&self, speed: f32) {
        PLAYERS.call_void(
            c"setSpeed",
            c"(JF)V",
            &[Arg::Long(self.id), Arg::Float(speed)],
        );
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        LIVE.with_borrow_mut(|live| live.remove(&self.id));
        self.call(c"release");
    }
}

/// An event of Kotlin's `VideoPlayer`, whose companion documents the numbers.
/// It comes from the main looper, never from inside a call to Kotlin.
extern "system" fn native_event(
    env: *mut JNIEnv,
    _class: jclass,
    id: jlong,
    event: jint,
    time: jlong,
    width: jint,
    height: jint,
    message: jstring,
) {
    let Some(live) = LIVE.with_borrow(|live| live.get(&id).cloned()) else {
        return;
    };
    let elapsed = Duration::from_millis(u64::try_from(time).unwrap_or(0));
    let event = match event {
        0 => VideoEvent::Initialized {
            duration: elapsed,
            size: live.size.get(),
        },
        1 => {
            let size = Size::new(width as f32, height as f32);
            live.size.set(size);
            open_output(id, &live.frames, (width, height), time);
            VideoEvent::Resized(size)
        }
        2 => {
            if live.frames.wants_pixels() {
                let size = live.frames.lock().size;
                set_output(id, &live.frames, size, true);
            }
            VideoEvent::Frame
        }
        3 => VideoEvent::Position(elapsed),
        4 => VideoEvent::Buffered(vec![DurationRange {
            start: Duration::ZERO,
            end: elapsed,
        }]),
        5 => VideoEvent::Buffering(true),
        6 => VideoEvent::Buffering(false),
        7 => VideoEvent::Playing(true),
        8 => VideoEvent::Playing(false),
        9 => VideoEvent::Completed,
        // SAFETY: JNI passes a valid env and a local `String` reference.
        10 => {
            VideoEvent::Failed(unsafe { java::string_from_java(env, message) }.unwrap_or_default())
        }
        _ => return,
    };
    // Outside the engine: listeners may do anything.
    live.events.send(event);
    with_shell(|_| {});
}

/// Gives the player a surface for a `width` by `height` video, but none
/// larger than the screen, whose longer side is `limit` pixels.
fn open_output(id: i64, frames: &Frames, (width, height): (i32, i32), limit: i64) {
    let longer = f64::from(width.max(height));
    #[expect(clippy::cast_precision_loss, reason = "screens are small")]
    let scale = (limit as f64 / longer).min(1.);
    #[expect(clippy::cast_possible_truncation, reason = "at most the video's size")]
    let side = |length: i32| ((f64::from(length) * scale).round() as i32).max(1);
    let pixels = frames.lock().pixels;
    set_output(id, frames, (side(width), side(height)), pixels);
}

fn set_output(id: i64, frames: &Frames, (width, height): (i32, i32), pixels: bool) {
    let usage = if pixels {
        HardwareBufferUsage::CPU_READ_OFTEN
    } else {
        HardwareBufferUsage::GPU_SAMPLED_IMAGE
    } | HardwareBufferUsage::GPU_COLOR_OUTPUT;
    let reader = ImageReader::new_with_usage(width, height, ImageFormat::RGBA_8888, usage, IMAGES);
    let opened = reader.and_then(|reader| Ok((reader.window()?, reader)));
    let (window, reader) = match opened {
        Ok(opened) => opened,
        Err(error) => {
            eprintln!("Incular: cannot make a {width}x{height} surface for a video: {error}");
            return;
        }
    };
    let Some(env) = java::env() else { return };
    // SAFETY: `env` is this thread's; the local reference is deleted once.
    unsafe {
        let surface = window.to_surface(env.cast());
        PLAYERS.call_void(
            c"setOutput",
            c"(JLandroid/view/Surface;II)V",
            &[
                Arg::Long(id),
                Arg::Object(surface.cast()),
                Arg::Int(width),
                Arg::Int(height),
            ],
        );
        if let Some(delete) = (**env).DeleteLocalRef {
            delete(env, surface.cast());
        }
    }
    let mut state = frames.lock();
    state.reader = Some(Arc::new(Reader(reader)));
    state.size = (width, height);
    state.pixels = pixels;
    state.wants_pixels = false;
}

/// Images in use at once: one on screen, two the GPU still reads, and the two
/// that taking the newest one needs.
const IMAGES: i32 = 5;

struct Reader(ImageReader);

// SAFETY: every function of `AImageReader` takes its lock.
unsafe impl Send for Reader {}
// SAFETY: as above.
unsafe impl Sync for Reader {}

/// An image and the reader that it must not outlive; fields drop in order.
struct Held {
    image: Image,
    _reader: Arc<Reader>,
}

// SAFETY: an image has one owner, and giving it back takes its reader's lock.
unsafe impl Send for Held {}

/// The frames of one player, shared by the UI and the rendering thread.
#[derive(Clone, Default)]
struct Frames(Arc<Mutex<FrameState>>);

#[derive(Default)]
struct FrameState {
    reader: Option<Arc<Reader>>,
    size: (i32, i32),
    /// Whether the reader's images are for the CPU.
    pixels: bool,
    /// The renderer cannot show hardware buffers.
    wants_pixels: bool,
    image: Option<Held>,
    texture: Option<GpuTexture>,
}

impl Frames {
    fn lock(&self) -> MutexGuard<'_, FrameState> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn wants_pixels(&self) -> bool {
        self.lock().wants_pixels
    }
}

impl GpuTextureSource for Frames {
    fn texture(&self, gpu: &GpuDevice, _size: PhysicalSize) -> Option<GpuTexture> {
        let mut state = self.lock();
        if state.texture.as_ref().is_some_and(|old| old.gpu() != gpu) {
            state.texture = None;
        }
        let reader = state.reader.clone()?;
        if !state.pixels && !gpu.supports_hardware_buffers() {
            state.wants_pixels = true;
            return None;
        }
        // Waits for GL to finish the image.
        let newest = match reader.0.acquire_latest_image() {
            Ok(AcquireResult::Image(image)) => Some(Held {
                image,
                _reader: reader,
            }),
            // The GPU is behind: the old frame stays for now.
            Ok(_) => None,
            Err(error) => {
                eprintln!("Incular: cannot take a video frame: {error}");
                None
            }
        };
        let is_new = newest.is_some();
        if let Some(image) = newest
            && let Some(old) = state.image.replace(image)
        {
            // Commands that read the old image were submitted before this.
            gpu.queue().on_submitted_work_done(move || drop(old));
        }
        if is_new || state.texture.is_none() {
            let shown = if state.pixels {
                state.upload(gpu)
            } else {
                state.import(gpu)
            };
            match shown {
                Ok(texture) => state.texture = texture,
                Err(error) => eprintln!("Incular: cannot show a video frame: {error}"),
            }
        }
        state.texture.clone()
    }

    fn release(&self, _gpu: &GpuDevice) {
        self.lock().texture = None;
    }
}

type Shown = Result<Option<GpuTexture>, Box<dyn std::error::Error>>;

impl FrameState {
    fn import(&self, gpu: &GpuDevice) -> Shown {
        let Some(held) = &self.image else {
            return Ok(None);
        };
        // Opened anew for each frame, also when a buffer comes back: that is
        // what makes the GPU forget what it had cached of it.
        let texture = gpu.open_hardware_buffer(&held.image.hardware_buffer()?.acquire())?;
        Ok(Some(texture.with_alpha(TextureAlpha::Opaque)))
    }

    /// Copies the image through the CPU, for OpenGL renderers.
    fn upload(&self, gpu: &GpuDevice) -> Shown {
        let Some(held) = &self.image else {
            return Ok(None);
        };
        let size = Extent3d {
            width: u32::try_from(held.image.width()?)?,
            height: u32::try_from(held.image.height()?)?,
            depth_or_array_layers: 1,
        };
        let same = |old: &&GpuTexture| old.texture().size() == size;
        let texture = match self.texture.as_ref().filter(same) {
            Some(texture) => texture.clone(),
            None => gpu.create_texture(&TextureDescriptor {
                label: Some("incular video"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: TextureFormat::Rgba8Unorm,
                usage: TextureUsages::COPY_DST | TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })?,
        };
        gpu.queue().write_texture(
            TexelCopyTextureInfo {
                texture: texture.texture(),
                mip_level: 0,
                origin: Origin3d::ZERO,
                aspect: TextureAspect::All,
            },
            held.image.plane_data(0)?,
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(u32::try_from(held.image.plane_row_stride(0)?)?),
                rows_per_image: None,
            },
            size,
        );
        Ok(Some(texture.with_alpha(TextureAlpha::Opaque)))
    }
}
