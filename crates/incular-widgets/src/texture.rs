//! View-scoped host frames rendered without rebuilding their texture widget.

use crate::{CustomPaint, CustomPainter, RepaintBoundary, Widget};
use incular_core::{Offset, Rect, Size, reactivity::DependencySource};
use incular_image::ImageHandle;
use incular_rendering::{
    Canvas, DisplayList, ExternalTexture, ExternalTextureFrame, FilterQuality,
};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::{Rc, Weak},
    sync::atomic::{AtomicU64, Ordering},
};

/// Host-owned texture IDs for one presentation scope.
///
/// A producer either publishes immutable CPU images, which the renderer
/// uploads, or sets an [`ExternalTexture`] whose frames already live on the
/// GPU and says when a new one is available. Use a distinct registry for
/// each view. A lookup stays in its nearest scope; dropping a registration
/// makes that ID blank until registered again.
#[derive(Clone, Default)]
pub struct TextureRegistry(Rc<RegistryState>);

#[derive(Default)]
struct RegistryState {
    slots: RefCell<BTreeMap<u64, Weak<TextureSlot>>>,
}

/// What a producer currently shows.
#[derive(Clone)]
enum Content {
    Image(ImageHandle),
    External(ExternalTexture),
}

/// What a mounted texture painted last.
enum Painted {
    Image(ImageHandle),
    External(ExternalTextureFrame),
}

impl Painted {
    fn newest(content: &Content) -> Self {
        match content {
            Content::Image(image) => Self::Image(image.clone()),
            Content::External(texture) => Self::External(texture.latest()),
        }
    }

    /// Whether a frozen texture can go on showing this. A GPU frame that no
    /// renderer drew yet, or whose device is gone, holds nothing.
    fn holds_frame(&self) -> bool {
        match self {
            Self::Image(_) => true,
            Self::External(frame) => frame.has_frame(),
        }
    }

    /// This frame, safe from what its producer does next.
    fn held(&self) -> Self {
        match self {
            Self::Image(image) => Self::Image(image.clone()),
            Self::External(frame) => Self::External(frame.hold()),
        }
    }
}

thread_local! {
    /// Producers of this UI thread that a [`TextureFrameNotifier`] can name.
    static NOTIFIED: RefCell<BTreeMap<u64, Weak<TextureSlot>>> =
        const { RefCell::new(BTreeMap::new()) };
}

struct TextureSlot {
    registry: Weak<RegistryState>,
    id: u64,
    live: Cell<bool>,
    generation: Cell<u64>,
    /// Key of the live producer's notifiers, once it handed one out.
    notifier: Cell<Option<u64>>,
    content: RefCell<Option<Content>>,
    live_repaint: DependencySource,
    frozen_repaint: DependencySource,
}

impl TextureSlot {
    fn mark_frame_available(&self) -> bool {
        let Some(Content::External(texture)) = self.content.borrow().clone() else {
            return false;
        };
        texture.advance();
        self.live_repaint.notify();
        if !texture.has_frame() {
            self.frozen_repaint.notify();
        }
        true
    }
}

impl Drop for TextureSlot {
    fn drop(&mut self) {
        // Unregistered IDs queried by a single widget leave no permanent
        // map entry when that widget is removed.
        if let Some(registry) = self.registry.upgrade() {
            registry.slots.borrow_mut().remove(&self.id);
        }
    }
}

/// A registered texture ID already has a live producer in this scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("texture {0} is already registered in this view")]
pub struct TextureAlreadyRegistered(pub u64);

impl TextureRegistry {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn slot(&self, id: u64) -> Rc<TextureSlot> {
        let mut slots = self.0.slots.borrow_mut();
        if let Some(slot) = slots.get(&id).and_then(Weak::upgrade) {
            return slot;
        }
        let slot = Rc::new(TextureSlot {
            registry: Rc::downgrade(&self.0),
            id,
            live: Cell::new(false),
            generation: Cell::new(0),
            notifier: Cell::new(None),
            content: RefCell::new(None),
            live_repaint: DependencySource::default(),
            frozen_repaint: DependencySource::default(),
        });
        slots.insert(id, Rc::downgrade(&slot));
        slot
    }

    /// Associates a producer with an ID in this view. A new registration
    /// starts without a frame, even when reusing an earlier producer's ID.
    pub fn register(
        &self,
        texture_id: u64,
    ) -> Result<TextureRegistration, TextureAlreadyRegistered> {
        let slot = self.slot(texture_id);
        if slot.live.replace(true) {
            return Err(TextureAlreadyRegistered(texture_id));
        }
        Ok(TextureRegistration(slot))
    }

    /// Makes this registry visible to descendant [Texture] widgets.
    #[must_use]
    pub fn scope(&self, child: impl Into<Widget>) -> Widget {
        Widget::environment_scope_with_notification(self.clone(), child.into(), |a, b| {
            !Rc::ptr_eq(&a.0, &b.0)
        })
    }
}

/// A single live producer. Dropping it clears the frame and releases its ID.
pub struct TextureRegistration(Rc<TextureSlot>);

impl TextureRegistration {
    #[must_use]
    pub fn texture_id(&self) -> u64 {
        self.0.id
    }

    /// Publishes the most recent frame without waking frozen consumers
    /// that already displayed this producer. Returns false for an empty
    /// image or the same immutable image that is already current.
    pub fn publish(&self, image: ImageHandle) -> bool {
        let decoded = image.decoded();
        if decoded.width() == 0 || decoded.height() == 0 {
            return false;
        }
        if let Some(Content::Image(old)) = &*self.0.content.borrow()
            && old.id() == image.id()
        {
            return false;
        }
        self.show(Content::Image(image));
        true
    }

    /// Shows the frames of a GPU producer from now on, in place of anything
    /// published before. Its first frame counts as available at once; call
    /// [`Self::mark_frame_available`] for every later one.
    ///
    /// The renderer asks the producer for its texture when it draws, so no
    /// pixels pass through CPU memory. Frozen consumers keep what they show.
    pub fn set_external_texture(&self, texture: ExternalTexture) {
        self.show(Content::External(texture));
    }

    /// Says that the [`ExternalTexture`] has a new frame (Flutter's
    /// `markTextureFrameAvailable`). Repaints the textures showing it,
    /// without a rebuild or layout; frozen ones only while they have no
    /// frame to hold. Returns false when this producer shows no external
    /// texture.
    pub fn mark_frame_available(&self) -> bool {
        self.0.mark_frame_available()
    }

    /// A handle that a producer on another thread can take along. It only
    /// works back on this thread, for example inside `UiDispatcher::dispatch`.
    #[must_use]
    pub fn notifier(&self) -> TextureFrameNotifier {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let key = self.0.notifier.get().unwrap_or_else(|| {
            let key = NEXT.fetch_add(1, Ordering::Relaxed);
            self.0.notifier.set(Some(key));
            NOTIFIED.with_borrow_mut(|slots| slots.insert(key, Rc::downgrade(&self.0)));
            key
        });
        TextureFrameNotifier(key)
    }

    fn show(&self, content: Content) {
        let old = self.0.content.borrow_mut().replace(content);
        // Frozen textures may have nothing to hold on to yet.
        let blank = match &old {
            None => true,
            Some(Content::Image(_)) => false,
            Some(Content::External(texture)) => !texture.has_frame(),
        };
        self.0.live_repaint.notify();
        if blank {
            self.0.frozen_repaint.notify();
        }
    }
}

impl Drop for TextureRegistration {
    fn drop(&mut self) {
        self.0.live.set(false);
        if let Some(key) = self.0.notifier.take() {
            // The thread may be exiting, and its map already gone.
            let _ = NOTIFIED.try_with(|slots| slots.borrow_mut().remove(&key));
        }
        self.0.generation.set(
            self.0
                .generation
                .get()
                .checked_add(1)
                .expect("texture generation exhausted"),
        );
        let had_content = self.0.content.borrow_mut().take().is_some();
        if had_content {
            self.0.live_repaint.notify();
            self.0.frozen_repaint.notify();
        }
    }
}

/// Names a [`TextureRegistration`] across threads.
///
/// ```ignore
/// let notifier = registration.notifier();
/// let dispatcher = cx.dispatcher();
/// std::thread::spawn(move || {
///     while decode_next_frame() {
///         dispatcher.dispatch(move |_| {
///             notifier.mark_frame_available();
///         });
///     }
/// });
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TextureFrameNotifier(u64);

impl TextureFrameNotifier {
    /// [`TextureRegistration::mark_frame_available`] on the UI thread of the
    /// registration. Returns false, doing nothing, on any other thread and
    /// once the registration was dropped.
    pub fn mark_frame_available(self) -> bool {
        let slot = NOTIFIED.with_borrow(|slots| slots.get(&self.0).and_then(Weak::upgrade));
        slot.is_some_and(|slot| slot.mark_frame_available())
    }
}

/// A view-scoped host texture, scaled to the parent allocation.
///
/// Unregistered IDs and textures outside a registry scope paint blank.
/// Publishing a frame repaints the real mounted picture, not the widget
/// or its layout. The sampling default is bilinear ([FilterQuality::Low]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Texture {
    texture_id: u64,
    freeze: bool,
    filter_quality: FilterQuality,
}

impl Texture {
    #[must_use]
    pub const fn new(texture_id: u64) -> Self {
        Self {
            texture_id,
            freeze: false,
            filter_quality: FilterQuality::Low,
        }
    }

    #[must_use]
    pub const fn texture_id(&self) -> u64 {
        self.texture_id
    }

    #[must_use]
    pub const fn is_frozen(&self) -> bool {
        self.freeze
    }

    #[must_use]
    pub const fn configured_filter_quality(&self) -> FilterQuality {
        self.filter_quality
    }

    #[must_use]
    pub const fn freeze(mut self, freeze: bool) -> Self {
        self.freeze = freeze;
        self
    }

    #[must_use]
    pub const fn filter_quality(mut self, quality: FilterQuality) -> Self {
        self.filter_quality = quality;
        self
    }
}

#[derive(Default)]
struct PresentedFrame {
    slot: Weak<TextureSlot>,
    generation: u64,
    painted: Option<Painted>,
}

#[derive(Default)]
struct TextureMount(RefCell<PresentedFrame>);

impl crate::tree::RetainedState for TextureMount {
    const DISPOSE_ON_UNMOUNT: bool = true;

    fn dispose(&self) {
        *self.0.borrow_mut() = PresentedFrame::default();
    }

    fn rebind_revision(&self, _: Rc<Cell<u64>>) {}
}

struct TexturePainter {
    slot: Option<Rc<TextureSlot>>,
    presented: Rc<TextureMount>,
    config: Texture,
}

impl CustomPainter for TexturePainter {
    fn paint(&self, size: Size) -> DisplayList {
        let Some(slot) = &self.slot else {
            self.presented.0.borrow_mut().painted = None;
            return DisplayList::default();
        };
        let mut presented = self.presented.0.borrow_mut();
        let changed_source = !presented
            .slot
            .upgrade()
            .is_some_and(|last| Rc::ptr_eq(&last, slot))
            || presented.generation != slot.generation.get();
        let holds = presented.painted.as_ref().is_some_and(Painted::holds_frame);
        if changed_source || !self.config.freeze || !holds {
            presented.slot = Rc::downgrade(slot);
            presented.generation = slot.generation.get();
            presented.painted = slot.content.borrow().as_ref().map(Painted::newest);
        }
        if self.config.freeze {
            presented.painted = presented.painted.as_ref().map(Painted::held);
        }
        let Some(painted) = &presented.painted else {
            return DisplayList::default();
        };
        let destination = Rect::from_origin_size(Offset::ZERO, size);
        let sampling = self.config.filter_quality.sampling();
        let mut canvas = Canvas::default();
        match painted {
            Painted::Image(image) => {
                let decoded = image.decoded();
                let source = Rect::from_origin_size(
                    Offset::ZERO,
                    Size::new(decoded.width() as f32, decoded.height() as f32),
                );
                canvas.image_with_sampling(image.clone(), source, destination, sampling);
            }
            Painted::External(frame) => {
                canvas.external_texture(frame.clone(), destination, sampling);
            }
        }
        canvas.finish()
    }

    fn should_repaint(&self, old: &Self) -> bool {
        self.config != old.config
            || match (&self.slot, &old.slot) {
                (Some(a), Some(b)) => !Rc::ptr_eq(a, b),
                (None, None) => false,
                _ => true,
            }
    }

    fn repaint_source(&self) -> Option<DependencySource> {
        self.slot.as_ref().map(|slot| {
            if self.config.freeze {
                slot.frozen_repaint.clone()
            } else {
                slot.live_repaint.clone()
            }
        })
    }
}

impl From<Texture> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(config: Texture) -> Self {
        Widget::mount_scoped_builder(
            |_| TextureMount::default(),
            move |presented, context| {
                let slot = context
                    .depend_on::<TextureRegistry>()
                    .map(|registry| registry.slot(config.texture_id));
                RepaintBoundary::new(CustomPaint::from_painter_filling(TexturePainter {
                    slot,
                    presented: presented.clone(),
                    config,
                }))
                .into()
            },
        )
    }
}
