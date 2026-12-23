//! Deciding whether a rebuilt description says what an element already shows.
//!
//! A rebuild usually describes most of its subtree again, equal but newly
//! allocated. Comparing the whole subtree at every element on the way down
//! would repeat the comparison of the deepest widgets at each ancestor. The
//! comparison therefore keeps what it found out: the equal subtrees it
//! passed, and the path to the first difference. The update that follows
//! walks the same widgets in the same order and takes those verdicts instead
//! of comparing again, so one rebuild compares each widget about once.

use std::cell::{Cell, RefCell};

use super::{Widget, WidgetKind};
use crate::tree::Key;
use incular_core::recursion::with_recursive_tree_stack;

/// How deep one comparison looks. Below this a subtree counts as changed, and
/// the update compares it afresh once it gets there.
const MAX_DEPTH: usize = 128;
/// Levels compared between two checks of the remaining stack.
const STACK_CHECK_INTERVAL: usize = 8;

/// Identifies a description by its allocation. Never dereferenced.
type Address = *const ();

/// What a comparison found for one pair of descriptions.
struct Verdict {
    old: Address,
    new: Address,
    unchanged: bool,
}

/// Comparisons whose update is still running, innermost last. Each is a
/// stretch of verdicts in the order an update visits the widgets: a changed
/// widget, then those of its children. An equal subtree has only its own.
struct Comparisons {
    verdicts: RefCell<Vec<Verdict>>,
    /// The next verdict of the innermost comparison to be asked for.
    next: Cell<usize>,
    /// Descriptions the running comparison is inside, zero between two.
    depth: Cell<usize>,
}

thread_local! {
    static COMPARISONS: Comparisons = const {
        Comparisons {
            verdicts: RefCell::new(Vec::new()),
            next: Cell::new(0),
            depth: Cell::new(0),
        }
    };
}

/// Keeps the verdicts of a comparison for the update it belongs to.
///
/// Verdicts name descriptions by address. Drop this no later than the old
/// and the new description that were compared: they own every description a
/// verdict names, so until then no other can have the same address.
#[must_use = "the verdicts below a changed widget last as long as this"]
pub(in crate::tree) struct ChangedWidget {
    /// The length and cursor to go back to, if this comparison was made for
    /// this widget rather than found in the one of an ancestor.
    outer: Option<(usize, usize)>,
}

impl ChangedWidget {
    /// A change found without comparing the subtree.
    pub(in crate::tree) const fn uncompared() -> Self {
        Self { outer: None }
    }
}

impl Drop for ChangedWidget {
    fn drop(&mut self) {
        if let Some((length, next)) = self.outer {
            COMPARISONS.with(|comparisons| {
                comparisons.verdicts.borrow_mut().truncate(length);
                comparisons.next.set(next);
            });
        }
    }
}

impl Comparisons {
    fn record(&self, old: &Widget, new: &Widget, unchanged: bool) {
        self.verdicts.borrow_mut().push(Verdict {
            old: old.address(),
            new: new.address(),
            unchanged,
        });
    }

    /// The verdict an ancestor's comparison reached for this pair.
    fn known(&self, old: &Widget, new: &Widget) -> Option<bool> {
        let next = self.next.get();
        let verdicts = self.verdicts.borrow();
        let verdict = verdicts.get(next)?;
        if verdict.old != old.address() || verdict.new != new.address() {
            return None;
        }
        self.next.set(next + 1);
        Some(verdict.unchanged)
    }

    fn compare(&self, old: &Widget, new: &Widget) -> bool {
        let depth = self.depth.get();
        if depth == MAX_DEPTH {
            return false;
        }
        // An update claims the global key of every widget it visits, which
        // finds a second use of the key elsewhere. It has to visit this one.
        if depth > 0 && new.key().and_then(Key::global_identity).is_some() {
            return false;
        }
        // The inspector shows where each widget was built.
        #[cfg(feature = "devtools")]
        if depth > 0
            && (old.inspector_source() != new.inspector_source()
                || old.inspector_source_is_framework() != new.inspector_source_is_framework())
        {
            return false;
        }
        let start = self.verdicts.borrow().len();
        self.record(old, new, false);
        let _inside = Inside::enter(&self.depth);
        let unchanged = if depth.is_multiple_of(STACK_CHECK_INTERVAL) {
            with_recursive_tree_stack(|| old.describes_same(new))
        } else {
            old.describes_same(new)
        };
        if unchanged {
            self.verdicts.borrow_mut().truncate(start);
            self.record(old, new, true);
        }
        unchanged
    }
}

/// Counts one level of a comparison, on unwinding too.
struct Inside<'a>(&'a Cell<usize>);
impl<'a> Inside<'a> {
    fn enter(depth: &'a Cell<usize>) -> Self {
        depth.set(depth.get() + 1);
        Self(depth)
    }
}
impl Drop for Inside<'_> {
    fn drop(&mut self) {
        self.0.set(self.0.get() - 1);
    }
}

impl Widget {
    fn address(&self) -> Address {
        std::rc::Rc::as_ptr(&self.node).cast()
    }

    /// Compares two descriptions inside a running comparison; `None` when
    /// none runs, or the plain equality is asked for.
    pub(super) fn compare_nested(&self, other: &Self) -> Option<bool> {
        COMPARISONS.with(|comparisons| {
            (comparisons.depth.get() > 0).then(|| comparisons.compare(self, other))
        })
    }

    /// Compares the description an element shows with the `incoming` one.
    /// `None` means that they are equal all the way down, so the element and
    /// everything below it can stay. Otherwise hold the result while the
    /// element and its children update.
    pub(in crate::tree) fn changed_by(&self, incoming: &Self) -> Option<ChangedWidget> {
        if self.ptr_eq(incoming) {
            return None;
        }
        COMPARISONS.with(|comparisons| {
            if let Some(unchanged) = comparisons.known(self, incoming) {
                return (!unchanged).then_some(ChangedWidget { outer: None });
            }
            let outer = comparisons.verdicts.borrow().len();
            let changed = ChangedWidget {
                outer: Some((outer, comparisons.next.get())),
            };
            if comparisons.compare(self, incoming) {
                return None;
            }
            // The first verdict is this widget's own.
            comparisons.next.set(outer + 1);
            Some(changed)
        })
    }

    /// Whether this node and, through [`PartialEq`], its children describe
    /// the same as `other`.
    pub(super) fn describes_same(&self, other: &Self) -> bool {
        if self.key() != other.key()
            || self.is_container_descriptor() != other.is_container_descriptor()
            || self.is_raw_keyboard_listener() != other.is_raw_keyboard_listener()
        {
            return false;
        }
        match (self.kind(), other.kind()) {
            // An eager wheel holds its children behind a delegate. Sharing
            // the immutable config proves equality without visiting them.
            (
                WidgetKind::ListWheelScrollView { config: left },
                WidgetKind::ListWheelScrollView { config: right },
            )
            | (
                WidgetKind::ListWheelViewport { config: left },
                WidgetKind::ListWheelViewport { config: right },
            ) => std::rc::Rc::ptr_eq(left, right) && self.same_semantic_properties(other),
            (
                WidgetKind::LayoutBuilder {
                    retained: Some(left),
                    ..
                },
                WidgetKind::LayoutBuilder {
                    retained: Some(right),
                    ..
                },
            ) if left.same_mount_template(right) => self.same_semantic_properties(other),
            (left, right) => left == right && self.same_semantic_properties(other),
        }
    }
}
