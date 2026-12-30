//! Keeps the newest frame of a producer for the screen.

use crate::{
    frame::{Opened, Rotation, VideoFrame},
    native::Imports,
};
use incular_core::ValueNotifier;
use incular_platform::{PhysicalSize, device::post_to_ui_thread};
use incular_rendering::ExternalTexture;
use incular_wgpu::{GpuDevice, GpuTexture, GpuTextureSource, external_texture};
use incular_widgets::{TextureRegistration, TextureRegistry};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    fmt,
    rc::{Rc, Weak},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

/// Where a camera, a screen capture or a decoder puts its frames for the
/// screen. A [`VideoView`](crate::VideoView) shows the newest one.
///
/// Clones are the same texture, and it may be used from any thread. A frame
/// costs nothing until a view draws it, and one that a newer frame overtakes
/// is never drawn. A new frame repaints its views, without a build or layout.
#[derive(Clone)]
pub struct VideoTexture(Arc<Shared>);

struct Shared {
    /// Names the texture in [`VIEWS`].
    id: u64,
    frames: Mutex<Frames>,
    /// Some view of it was made.
    has_views: AtomicBool,
    /// The UI thread has yet to hear of a frame, so it needs no other word.
    is_announced: AtomicBool,
}

#[derive(Default)]
struct Frames {
    /// Waits to be drawn.
    newest: Option<VideoFrame>,
    /// Was drawn last. It is kept for a GPU device that is replaced.
    drawn: Option<VideoFrame>,
    opened: Option<GpuTexture>,
    /// What the next frame may be copied over.
    kept: Option<GpuTexture>,
    /// The GPU reads the memory of `drawn` itself.
    reads_frame: bool,
    imports: Imports,
}

/// What a view must know to lay a frame out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Shape {
    /// Cropped, but not turned.
    pub(crate) size: PhysicalSize,
    pub(crate) rotation: Rotation,
}

impl VideoFrame {
    fn shape(&self) -> Shape {
        Shape {
            size: self.cropped_size(),
            rotation: self.rotation(),
        }
    }
}

thread_local! {
    /// The textures that views of this UI thread show.
    static VIEWS: RefCell<BTreeMap<u64, Weak<Views>>> = const { RefCell::new(BTreeMap::new()) };
}

/// The UI thread's side of a texture, for as long as a view of it lives.
pub(crate) struct Views {
    id: u64,
    pub(crate) registry: TextureRegistry,
    registration: TextureRegistration,
    pub(crate) shape: ValueNotifier<Option<Shape>>,
}

impl Drop for Views {
    fn drop(&mut self) {
        // Not when the thread ends, which has dropped the map by then.
        let _ = VIEWS.try_with(|views| {
            let mut views = views.borrow_mut();
            // A new view may have taken the place already.
            if views
                .get(&self.id)
                .is_some_and(|views| views.strong_count() == 0)
            {
                views.remove(&self.id);
            }
        });
    }
}

impl VideoTexture {
    #[must_use]
    pub fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self(Arc::new(Shared {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            frames: Mutex::default(),
            has_views: AtomicBool::new(false),
            is_announced: AtomicBool::new(false),
        }))
    }

    /// Shows `frame` from now on. Never waits.
    pub fn show(&self, frame: VideoFrame) {
        let overtaken = self.lock().newest.replace(frame);
        // Not under the lock: it may call into its producer.
        drop(overtaken);
        self.announce();
    }

    /// The frame that is or will be on screen.
    #[must_use]
    pub fn latest(&self) -> Option<VideoFrame> {
        let frames = self.lock();
        frames.newest.as_ref().or(frames.drawn.as_ref()).cloned()
    }

    /// Shows nothing until the next frame, and gives the producer its buffers
    /// back.
    pub fn clear(&self) {
        let old = std::mem::take(&mut *self.lock());
        drop(old);
        self.announce();
    }

    /// The frames for a [`TextureRegistration`] of your own, which has to be
    /// told of new ones. A [`VideoView`](crate::VideoView) does all of this.
    #[must_use]
    pub fn external_texture(&self) -> ExternalTexture {
        external_texture(Source(self.0.clone()))
    }

    fn lock(&self) -> MutexGuard<'_, Frames> {
        self.0.lock()
    }

    /// Tells the UI thread of a new frame, if it shows any.
    fn announce(&self) {
        if !self.0.has_views.load(Ordering::Acquire)
            || self.0.is_announced.swap(true, Ordering::AcqRel)
        {
            return;
        }
        let texture = self.clone();
        post_to_ui_thread(move || {
            // First: a frame from now on needs another word.
            texture.0.is_announced.store(false, Ordering::Release);
            let views = VIEWS.with_borrow(|views| views.get(&texture.0.id).and_then(Weak::upgrade));
            match views {
                Some(views) => {
                    let shape = texture.latest().map(|frame| frame.shape());
                    if views.shape.value_untracked() != shape {
                        views.shape.set_value(shape);
                    }
                    views.registration.mark_frame_available();
                }
                None => texture.0.has_views.store(false, Ordering::Release),
            }
        });
    }

    /// The UI thread's side of this texture, which all of its views share.
    pub(crate) fn views(&self) -> Rc<Views> {
        let known = VIEWS.with_borrow(|views| views.get(&self.0.id).and_then(Weak::upgrade));
        known.unwrap_or_else(|| {
            let registry = TextureRegistry::new();
            let registration = registry
                .register(0)
                .expect("a new registry has no other texture");
            registration.set_external_texture(self.external_texture());
            // Before looking at the frames, so that none is missed.
            self.0.has_views.store(true, Ordering::Release);
            let views = Rc::new(Views {
                id: self.0.id,
                registry,
                registration,
                shape: ValueNotifier::new(self.latest().map(|frame| frame.shape())),
            });
            VIEWS.with_borrow_mut(|all| all.insert(self.0.id, Rc::downgrade(&views)));
            views
        })
    }

    pub(crate) fn is_same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Default for VideoTexture {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for VideoTexture {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("VideoTexture")
    }
}

impl Shared {
    /// A panic leaves nothing half written behind.
    fn lock(&self) -> MutexGuard<'_, Frames> {
        self.frames.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The renderer's side of a texture.
struct Source(Arc<Shared>);

impl GpuTextureSource for Source {
    fn texture(&self, gpu: &GpuDevice, _size: PhysicalSize) -> Option<GpuTexture> {
        let mut frames = self.0.lock();
        if frames.opened.as_ref().is_some_and(|old| old.gpu() != gpu) {
            frames.close();
        }
        let (mut old, mut was_read) = (None, false);
        if let Some(newest) = frames.newest.take() {
            old = frames.drawn.replace(newest);
            frames.opened = None;
            was_read = std::mem::take(&mut frames.reads_frame);
        }
        if frames.opened.is_none() {
            frames.open(gpu);
        }
        let opened = frames.opened.clone();
        // Not under the lock: letting go of a frame may wait for its producer,
        // which may wait to show the next one. The GPU device may do so at
        // once, also with earlier frames.
        drop(frames);
        if was_read && let Some(old) = old {
            // Commands that read it were submitted before this, and its
            // producer writes over it once it is let go of.
            gpu.on_submitted_work_done(move || drop(old));
        }
        opened
    }

    fn release(&self, _gpu: &GpuDevice) {
        self.0.lock().close();
    }
}

impl Frames {
    fn open(&mut self, gpu: &GpuDevice) {
        let Some(frame) = &self.drawn else {
            return;
        };
        match frame.open_with(gpu, self.kept.take(), &mut self.imports) {
            Ok(Opened {
                texture,
                kept,
                reads_frame,
            }) => {
                self.opened = Some(texture);
                self.kept = kept;
                self.reads_frame = reads_frame;
            }
            Err(error) => tracing::warn!("cannot show a video frame: {error}"),
        }
    }

    /// Lets go of everything on the GPU.
    fn close(&mut self) {
        self.opened = None;
        self.kept = None;
        self.imports = Imports::default();
    }
}
