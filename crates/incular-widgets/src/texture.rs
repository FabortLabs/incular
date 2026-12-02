//! View-scoped host frames rendered without rebuilding their texture widget.

use crate::{CustomPaint, CustomPainter, RepaintBoundary, Widget};
use incular_core::{Offset, Rect, Size, reactivity::DependencySource};
use incular_image::ImageHandle;
use incular_rendering::{Canvas, DisplayList, FilterQuality};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::{Rc, Weak},
};

/// Host-owned texture IDs for one presentation scope.
///
/// A producer publishes immutable image frames on the UI thread; the
/// renderer uploads them through its ordinary wgpu image path. Use a
/// distinct registry for each view. A lookup stays in its nearest scope;
/// dropping a registration makes that ID blank until registered again.
#[derive(Clone, Default)]
pub struct TextureRegistry(Rc<RegistryState>);

#[derive(Default)]
struct RegistryState {
    slots: RefCell<BTreeMap<u64, Weak<TextureSlot>>>,
}

struct TextureSlot {
    registry: Weak<RegistryState>,
    id: u64,
    live: Cell<bool>,
    generation: Cell<u64>,
    frame: RefCell<Option<ImageHandle>>,
    live_repaint: DependencySource,
    frozen_repaint: DependencySource,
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
            frame: RefCell::new(None),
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
        let first = {
            let mut frame = self.0.frame.borrow_mut();
            if frame.as_ref().is_some_and(|old| old.id() == image.id()) {
                return false;
            }
            frame.replace(image).is_none()
        };
        self.0.live_repaint.notify();
        if first {
            self.0.frozen_repaint.notify();
        }
        true
    }
}

impl Drop for TextureRegistration {
    fn drop(&mut self) {
        self.0.live.set(false);
        self.0.generation.set(
            self.0
                .generation
                .get()
                .checked_add(1)
                .expect("texture generation exhausted"),
        );
        let had_frame = self.0.frame.borrow_mut().take().is_some();
        if had_frame {
            self.0.live_repaint.notify();
            self.0.frozen_repaint.notify();
        }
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
    frame: Option<ImageHandle>,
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
            self.presented.0.borrow_mut().frame = None;
            return DisplayList::default();
        };
        let mut presented = self.presented.0.borrow_mut();
        let changed_source = !presented
            .slot
            .upgrade()
            .is_some_and(|last| Rc::ptr_eq(&last, slot))
            || presented.generation != slot.generation.get();
        if changed_source || !self.config.freeze || presented.frame.is_none() {
            presented.slot = Rc::downgrade(slot);
            presented.generation = slot.generation.get();
            presented.frame = slot.frame.borrow().clone();
        }
        let Some(image) = &presented.frame else {
            return DisplayList::default();
        };
        let frame = image.decoded();
        let source = Rect::from_origin_size(
            Offset::ZERO,
            Size::new(frame.width() as f32, frame.height() as f32),
        );
        let mut canvas = Canvas::default();
        canvas.image_with_sampling(
            image.clone(),
            source,
            Rect::from_origin_size(Offset::ZERO, size),
            self.config.filter_quality.sampling(),
        );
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
