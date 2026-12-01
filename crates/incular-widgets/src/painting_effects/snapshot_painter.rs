//! Independent live and cached-image painting for SnapshotWidget.

use std::{
    any::{Any, type_name},
    cell::RefCell,
    fmt,
    rc::Rc,
    sync::Arc,
};

use incular_core::{
    ChangeNotifier, ChangeNotifierSubscription, Offset, Rect, Size,
    memory::allocations::ObjectLifetime, reactivity::DependencySource,
};
use incular_rendering::{DisplayList, LayerImageScene, PaintCommand};

/// Delegate for painting either live snapshot content or a captured image.
/// Geometry is local to the snapshot box; the surrounding tree positions it.
pub trait SnapshotPainter {
    /// Draws live content. Call `paint_child` to paint and record the child;
    /// omitting the call leaves it unpainted.
    fn paint(&self, _size: Size, paint_child: &mut dyn FnMut() -> DisplayList) -> DisplayList {
        paint_child()
    }

    /// Draws the current image without capturing the child again. The image
    /// exposes its original logical size, allocated pixels and capture DPR.
    fn paint_snapshot(&self, size: Size, image: &Arc<LayerImageScene>) -> DisplayList {
        default_snapshot_picture(size, image.clone())
    }

    /// Whether replacement with another painter of the same type requires
    /// repainting. A different type always repaints.
    fn should_repaint(&self, _old: &Self) -> bool
    where
        Self: Sized,
    {
        true
    }
}

struct PainterState {
    inner: Rc<dyn Any>,
    paint: fn(&dyn Any, Size, &mut dyn FnMut() -> DisplayList) -> DisplayList,
    paint_snapshot: fn(&dyn Any, Size, &Arc<LayerImageScene>) -> DisplayList,
    should_repaint: fn(&dyn Any, &dyn Any) -> bool,
    notifier: ChangeNotifier,
    source: DependencySource,
    allocation: RefCell<Option<ObjectLifetime>>,
}

/// Owns a typed snapshot painter and its notifications. Clones identify
/// the same delegate; notifying repaints without replacing the child image.
#[derive(Clone)]
pub struct SnapshotPainterHandle(Rc<PainterState>);

impl SnapshotPainterHandle {
    #[must_use]
    pub fn new<P: SnapshotPainter + 'static>(painter: P) -> Self {
        let class = type_name::<P>()
            .rsplit("::")
            .next()
            .unwrap_or("SnapshotPainter");
        Self(Rc::new(PainterState {
            inner: Rc::new(painter),
            paint: |p, size, child| {
                p.downcast_ref::<P>()
                    .expect("snapshot painter type")
                    .paint(size, child)
            },
            paint_snapshot: |p, size, image| {
                p.downcast_ref::<P>()
                    .expect("snapshot painter type")
                    .paint_snapshot(size, image)
            },
            should_repaint: |p, old| {
                old.downcast_ref::<P>().is_none_or(|old| {
                    p.downcast_ref::<P>()
                        .expect("snapshot painter type")
                        .should_repaint(old)
                })
            },
            notifier: ChangeNotifier::new(),
            source: DependencySource::default(),
            allocation: RefCell::new(ObjectLifetime::new_if_observed("widgets", class)),
        }))
    }

    /// Requests repaint of attached snapshot widgets without clearing their
    /// captured images or rebuilding their children.
    pub fn notify_listeners(&self) {
        let failure = self
            .0
            .notifier
            .notify_listeners_collecting_panics()
            .into_iter()
            .next();
        let repaint_failure = self.0.source.notify_collecting_panics().into_iter().next();
        if let Some(failure) = failure.or(repaint_failure) {
            std::panic::resume_unwind(failure);
        }
    }

    #[must_use]
    pub fn add_listener(&self, listener: impl Fn() + 'static) -> ChangeNotifierSubscription {
        self.0.notifier.add_listener(listener)
    }

    pub fn dispose(&self) {
        self.0.notifier.dispose();
        let event = self.0.allocation.borrow_mut().take();
        drop(event);
    }

    pub(crate) fn repaint_source(&self) -> DependencySource {
        self.0.source.clone()
    }

    pub(crate) fn should_repaint(&self, old: &Self) -> bool {
        self != old && (self.0.should_repaint)(self.0.inner.as_ref(), old.0.inner.as_ref())
    }

    pub(crate) fn paint(&self, size: Size, child: &mut dyn FnMut() -> DisplayList) -> DisplayList {
        (self.0.paint)(self.0.inner.as_ref(), size, child)
    }

    pub(crate) fn paint_snapshot(&self, size: Size, image: &Arc<LayerImageScene>) -> DisplayList {
        (self.0.paint_snapshot)(self.0.inner.as_ref(), size, image)
    }
}

impl fmt::Debug for SnapshotPainterHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SnapshotPainterHandle")
            .finish_non_exhaustive()
    }
}

impl PartialEq for SnapshotPainterHandle {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

pub(crate) fn default_snapshot_picture(size: Size, image: Arc<LayerImageScene>) -> DisplayList {
    let destination = Rect::from_origin_size(Offset::ZERO, size);
    let mut display = DisplayList::new();
    display.push(PaintCommand::LayerImage { image, destination });
    display
}
