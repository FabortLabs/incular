//! Frames that already live on the GPU, painted without passing through
//! CPU memory (Flutter's external textures).

use std::{
    any::Any,
    fmt,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

/// What a renderer backend keeps behind an [`ExternalTexture`].
///
/// This crate knows no GPU types, so it only passes the backend through:
/// the renderer that made it finds its own type again by downcasting.
/// Applications do not implement this; `incular-wgpu`'s `external_texture`
/// makes one from a source of `wgpu` textures.
pub trait ExternalTextureBackend: Any + Send + Sync {
    /// Whether a renderer already drew a frame of it that is still usable.
    fn has_frame(&self) -> bool;

    /// A backend that keeps showing the frame drawn last. It takes the frame
    /// when it is first drawn, and the newest one if there was none. Holding
    /// a held backend changes nothing.
    fn hold(self: Arc<Self>) -> Arc<dyn ExternalTextureBackend>;
}

/// A producer of GPU frames, shared between the widget that paints it and
/// the renderer that asks it for the newest frame.
///
/// Clones name the same producer.
#[derive(Clone)]
pub struct ExternalTexture {
    backend: Arc<dyn ExternalTextureBackend>,
    frame: Arc<AtomicU64>,
}

impl ExternalTexture {
    /// Wraps a renderer's backend. Its first frame counts as available.
    #[must_use]
    pub fn new(backend: Arc<dyn ExternalTextureBackend>) -> Self {
        Self {
            backend,
            frame: Arc::new(AtomicU64::new(1)),
        }
    }

    /// Says that the producer has a newer frame. Pictures that are to show it
    /// must be painted again with [`Self::latest`].
    pub fn advance(&self) {
        self.frame.fetch_add(1, Ordering::Relaxed);
    }

    /// The frame to paint now.
    #[must_use]
    pub fn latest(&self) -> ExternalTextureFrame {
        ExternalTextureFrame {
            backend: Arc::clone(&self.backend),
            frame: self.frame.load(Ordering::Relaxed),
        }
    }

    /// Whether a renderer already drew a frame that is still usable.
    #[must_use]
    pub fn has_frame(&self) -> bool {
        self.backend.has_frame()
    }
}

impl fmt::Debug for ExternalTexture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.latest().fmt(f)
    }
}

impl PartialEq for ExternalTexture {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.frame, &other.frame)
    }
}
impl Eq for ExternalTexture {}

/// One numbered frame of an [`ExternalTexture`], as a picture records it.
///
/// The number only tells a renderer whether it has seen the frame: the
/// producer hands out the newest one when the picture is drawn.
#[derive(Clone)]
pub struct ExternalTextureFrame {
    backend: Arc<dyn ExternalTextureBackend>,
    frame: u64,
}

impl ExternalTextureFrame {
    /// The renderer's own state of the producer.
    #[must_use]
    pub fn backend(&self) -> &Arc<dyn ExternalTextureBackend> {
        &self.backend
    }

    /// This frame as the renderer drew it last, whatever the producer does
    /// afterwards.
    #[must_use]
    pub fn hold(&self) -> Self {
        Self {
            backend: Arc::clone(&self.backend).hold(),
            frame: self.frame,
        }
    }

    /// Grows with every frame the producer announced.
    #[must_use]
    pub const fn number(&self) -> u64 {
        self.frame
    }

    /// Whether a renderer already drew a frame that is still usable.
    #[must_use]
    pub fn has_frame(&self) -> bool {
        self.backend.has_frame()
    }
}

impl fmt::Debug for ExternalTextureFrame {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ExternalTextureFrame")
            .field("backend", &Arc::as_ptr(&self.backend).cast::<()>())
            .field("frame", &self.frame)
            .finish()
    }
}

impl PartialEq for ExternalTextureFrame {
    fn eq(&self, other: &Self) -> bool {
        self.frame == other.frame && Arc::ptr_eq(&self.backend, &other.backend)
    }
}
impl Eq for ExternalTextureFrame {}
