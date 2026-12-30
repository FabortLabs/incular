//! Declarative widget values, kinds, and constructors.
//!
//! This module owns the immutable widget description consumed by the retained tree.

use std::mem::ManuallyDrop;

use super::*;

mod comparison;
mod constructors;
mod creation_site;
mod geometry;
mod structure;

pub(in crate::tree) use comparison::ChangedWidget;
pub use creation_site::CreationSite;
pub(in crate::tree) use geometry::{
    aligned_child_offset, enforced_constraints, fractional_constraints, physical_scroll_offset,
    scroll_constraints, scroll_delta_for_axis, scroll_size, scroll_translation,
    scroll_viewport_extent, sliver_anchor, sliver_mirror_origin, sliver_precision_origin,
    sliver_scroll_translation, sliver_viewport_size, unconstrained_constraints,
};
pub(crate) use structure::{LoweringFamily, WidgetChildren, WidgetType};

/// Immutable declarative descriptor node shared by cheap [`Widget`] handles.
///
/// The type is doc-hidden because `Widget` is the public transport value; the
/// node exists only as the reference-counted ownership boundary. Its fields are
/// crate-private so framework implementation code can keep exhaustive matching
/// local without exposing representation details to applications.
#[derive(Clone)]
pub(crate) struct WidgetNode {
    pub(crate) key: Option<Key>,
    pub(crate) kind: WidgetKind,
    /// Shared, not owned: giving a shared widget its own node (to bind its
    /// callbacks, on every rebuild) then copies a pointer instead of every
    /// label and action it carries.
    pub(crate) semantics: Option<Rc<SemanticProperties>>,
}

/// Validation belongs to the immutable allocation, so clones share its result
/// without retaining a second tree or a table of dead descriptor addresses.
/// Only global-key-free static subtrees are cached: global keys must still be
/// checked against the other branches of each incoming description.
#[derive(Clone)]
struct WidgetAllocation {
    node: WidgetNode,
    validation: Cell<u8>,
    /// [`WidgetType`] of the kind once something asked. Every reconciliation
    /// compares types several times.
    widget_type: Cell<Option<WidgetType>>,
    // Public diagnostic identity for a composition lowered to another kind.
    is_container: bool,
    // A focus-bound raw registration survives a temporarily absent callback.
    is_raw_keyboard_listener: bool,
    /// A lazy list wraps each row in an implied automatic keep-alive. Kept
    /// here, not in the semantic properties: a row that sets none of those
    /// would need a whole record for this one flag.
    implicit_keep_alive_scope: bool,
    /// The line that made this widget. Debug builds record it for every
    /// widget; builds with DevTools keep the ones tracked by hand.
    #[cfg(any(debug_assertions, feature = "devtools"))]
    inspector_source: Option<&'static std::panic::Location<'static>>,
    #[cfg(any(debug_assertions, feature = "devtools"))]
    inspector_source_is_framework: bool,
    /// The widget the application wrote, for one that lowers to a shared
    /// kind: `ListView` and `GridView` are both sliver viewports.
    #[cfg(debug_assertions)]
    written_as: Option<&'static str>,
}

/// A cheap immutable declarative widget handle.
///
/// Cloning a `Widget` clones one reference-counted descriptor pointer; retained
/// identity continues to belong exclusively to [`Element`].
/// Equality first recognizes the same descriptor allocation, then compares
/// distinct descriptors structurally. Clones therefore compare equal even if
/// a configuration value is non-reflexive (for example, a floating-point NaN).
pub struct Widget {
    /// Always live until the handle drops. An `Option` here would take the
    /// null pointer, which lets `Option<Widget>` stay one word.
    node: ManuallyDrop<Rc<WidgetAllocation>>,
}

impl Clone for Widget {
    fn clone(&self) -> Self {
        Self {
            node: self.node.clone(),
        }
    }
}

struct WidgetDropQueue {
    active: bool,
    pending: Vec<Rc<WidgetAllocation>>,
}

thread_local! {
    static WIDGET_DROP_QUEUE: RefCell<WidgetDropQueue> = const {
        RefCell::new(WidgetDropQueue {
            active: false,
            pending: Vec::new(),
        })
    };
}

impl Drop for Widget {
    #[inline]
    fn drop(&mut self) {
        // SAFETY: the handle is dropping, so nothing reads its node again.
        let node = unsafe { ManuallyDrop::take(&mut self.node) };
        // Most handles are clones, and dropping one only lowers the count.
        if Rc::strong_count(&node) == 1 {
            release(node);
        }
    }
}

/// Frees a descriptor nothing else holds. Child handles it held last queue
/// here instead of recursing, so a deep description cannot overflow the
/// stack.
#[inline(never)]
fn release(node: Rc<WidgetAllocation>) {
    struct ResetDropQueue<'a>(&'a RefCell<WidgetDropQueue>);
    impl Drop for ResetDropQueue<'_> {
        fn drop(&mut self) {
            self.0.borrow_mut().active = false;
        }
    }

    WIDGET_DROP_QUEUE.with(|queue| {
        {
            let mut queue = queue.borrow_mut();
            if queue.active {
                queue.pending.push(node);
                return;
            }
            queue.active = true;
        }
        let _reset = ResetDropQueue(queue);
        let mut next = Some(node);
        while let Some(node) = next {
            drop(node);
            next = queue.borrow_mut().pending.pop();
        }
    });
}

impl std::fmt::Debug for Widget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Widget")
            .field("key", &self.key())
            .field("kind", self.kind())
            .finish()
    }
}
impl PartialEq for Widget {
    fn eq(&self, other: &Self) -> bool {
        if self.ptr_eq(other) {
            return true;
        }
        if let Some(unchanged) = self.compare_nested(other) {
            return unchanged;
        }
        self.is_container_descriptor() == other.is_container_descriptor()
            && self.is_raw_keyboard_listener() == other.is_raw_keyboard_listener()
            && self.key() == other.key()
            && self.kind() == other.kind()
            && self.same_semantic_properties(other)
    }
}
