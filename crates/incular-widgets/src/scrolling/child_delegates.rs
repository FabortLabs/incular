//! Flutter's `SliverChildDelegate`s (`widgets/scroll_delegate.dart`): how a
//! lazy sliver gets its children and what each child is wrapped in.

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use crate::{IndexedSemantics, RepaintBoundary, Widget, tree::Key};

/// Maps a child and its index to its semantic index, or `None` to leave it
/// out of the semantic indexing (Flutter's `SemanticIndexCallback`).
pub type SemanticIndexCallback = Rc<dyn Fn(&Widget, usize) -> Option<usize>>;

/// Flutter's `SliverChildDelegate`: the children of a lazy sliver.
pub trait SliverChildDelegate {
    /// The child at `index`, wrapped as the delegate's flags say, or `None`
    /// past the last child.
    fn build(&self, index: usize) -> Option<Widget>;

    /// Flutter's `estimatedChildCount`: the number of children, which lazy
    /// slivers lay out exactly.
    fn estimated_child_count(&self) -> usize;

    /// A count available without probing the builder, if known.
    /// Lazy viewports can discover an unknown end during layout.
    fn estimated_child_count_hint(&self) -> Option<usize> {
        Some(self.estimated_child_count())
    }

    /// Reports the inclusive retained child range after a custom ListView
    /// or PageView finishes layout, including cached and kept-alive children.
    /// An empty layout reports `(0, 0)`. Provisional layout sweeps do not
    /// notify the delegate.
    fn did_finish_layout(&self, _first_index: usize, _last_index: usize) {}

    /// Resolves a retained keyed child to its current slot, when the
    /// delegate can do so without materializing children.
    fn find_index_by_key(&self, _key: &Key) -> Option<usize> {
        None
    }

    /// Whether this delegate can resolve keys without building children.
    #[doc(hidden)]
    fn can_find_index_by_key(&self) -> bool {
        self.has_explicit_children()
    }

    /// Whether children come from an already supplied ordered list.
    #[doc(hidden)]
    fn has_explicit_children(&self) -> bool {
        false
    }
}

/// The wrapping flags shared by Flutter's builder and list delegates.
#[derive(Clone)]
struct ChildWrapping {
    add_automatic_keep_alives: bool,
    add_repaint_boundaries: bool,
    add_semantic_indexes: bool,
    semantic_index_offset: usize,
    semantic_index_callback: SemanticIndexCallback,
}

impl Default for ChildWrapping {
    fn default() -> Self {
        Self {
            add_automatic_keep_alives: true,
            add_repaint_boundaries: true,
            add_semantic_indexes: true,
            semantic_index_offset: 0,
            // `_kDefaultSemanticIndexCallback`: the local index.
            semantic_index_callback: Rc::new(|_, index| Some(index)),
        }
    }
}

impl ChildWrapping {
    /// `SliverChildBuilderDelegate.build`'s wrapping, innermost first:
    /// repaint boundary, semantic index, automatic keep-alive. A wrapper
    /// uses a local alias of a global key; only the original keyed child
    /// participates in global element registration.
    fn wrap(&self, child: Widget, index: usize) -> Widget {
        let key = child.key().cloned();
        let mut child = child;
        if self.add_repaint_boundaries {
            child = RepaintBoundary::new(child).into();
        }
        if self.add_semantic_indexes
            && let Some(semantic_index) = (self.semantic_index_callback)(&child, index)
        {
            child =
                IndexedSemantics::new(semantic_index + self.semantic_index_offset, child).into();
        } else {
            // A delegate's opt-out must survive the viewport's slot-index
            // fallback. Explicit IndexedSemantics inside the row still wins.
            child = child.without_sliver_collection_index();
        }
        if self.add_automatic_keep_alives {
            child = child.with_implicit_keep_alive_scope();
        }
        retain_delegate_key(child, key)
    }
}

/// Gives a delegate wrapper the child's slot identity without registering
/// the child's global key twice.
fn retain_delegate_key(child: Widget, key: Option<Key>) -> Widget {
    match key {
        Some(key) if child.key() == Some(&key) => child,
        Some(Key::Global(key)) => child.with_key(Key::SliverDelegateGlobal(key)),
        Some(Key::GlobalObject(key)) => child.with_key(Key::SliverDelegateGlobalObject(key)),
        Some(key) => child.with_key(key),
        None => child,
    }
}

pub(super) fn with_row_repaint_boundary(child: Widget) -> Widget {
    let key = child.key().cloned();
    retain_delegate_key(RepaintBoundary::new(child).into(), key)
}

/// Delegate lookups use the original caller-supplied key, not the local
/// alias attached to a framework wrapper.
pub(super) fn lookup_child_index(find: &super::FindChildIndex, key: &Key) -> Option<usize> {
    match key {
        Key::SliverDelegateGlobal(key) => find(&Key::Global(*key)),
        Key::SliverDelegateGlobalObject(key) => find(&Key::GlobalObject(key.clone())),
        key => find(key),
    }
}

macro_rules! wrapping_setters {
    () => {
        /// Whether each child is wrapped in an `AutomaticKeepAlive`.
        /// Defaults to true.
        #[must_use]
        pub fn add_automatic_keep_alives(mut self, add: bool) -> Self {
            self.wrapping.add_automatic_keep_alives = add;
            self
        }

        /// Whether each child is wrapped in a `RepaintBoundary`. Defaults to
        /// true.
        #[must_use]
        pub fn add_repaint_boundaries(mut self, add: bool) -> Self {
            self.wrapping.add_repaint_boundaries = add;
            self
        }

        /// Whether each child is wrapped in an `IndexedSemantics`. Defaults
        /// to true.
        #[must_use]
        pub fn add_semantic_indexes(mut self, add: bool) -> Self {
            self.wrapping.add_semantic_indexes = add;
            self
        }

        /// Added to every semantic index. Defaults to 0.
        #[must_use]
        pub fn semantic_index_offset(mut self, offset: usize) -> Self {
            self.wrapping.semantic_index_offset = offset;
            self
        }

        /// Defaults to the child's index.
        #[must_use]
        pub fn semantic_index_callback(
            mut self,
            callback: impl Fn(&Widget, usize) -> Option<usize> + 'static,
        ) -> Self {
            self.wrapping.semantic_index_callback = Rc::new(callback);
            self
        }
    };
}

/// Flutter's `SliverChildBuilderDelegate`: children built on demand.
#[derive(Clone)]
pub struct SliverChildBuilderDelegate {
    builder: Rc<dyn Fn(usize) -> Option<Widget>>,
    child_count: Option<usize>,
    find_child_index: Option<super::FindChildIndex>,
    wrapping: ChildWrapping,
}

impl SliverChildBuilderDelegate {
    /// Without a [`Self::child_count`], the children end at the first index
    /// for which `builder` returns `None`.
    #[must_use]
    pub fn new(builder: impl Fn(usize) -> Option<Widget> + 'static) -> Self {
        Self {
            builder: Rc::new(builder),
            child_count: None,
            find_child_index: None,
            wrapping: ChildWrapping::default(),
        }
    }

    #[must_use]
    pub fn child_count(mut self, count: usize) -> Self {
        self.child_count = Some(count);
        self
    }

    /// Looks up a child's current index by key after the source is reordered.
    /// Return `None` when the keyed child is no longer in the delegate.
    #[must_use]
    pub fn find_child_index_callback(
        mut self,
        callback: impl Fn(&Key) -> Option<usize> + 'static,
    ) -> Self {
        self.find_child_index = Some(Rc::new(callback));
        self
    }

    wrapping_setters!();
}

impl SliverChildDelegate for SliverChildBuilderDelegate {
    fn build(&self, index: usize) -> Option<Widget> {
        if self.child_count.is_some_and(|count| index >= count) {
            return None;
        }
        super::lazy_builders::recover_child(index, false, || (self.builder)(index), Some)
            .map(|child| self.wrapping.wrap(child, index))
    }

    fn can_find_index_by_key(&self) -> bool {
        self.find_child_index.is_some()
    }

    fn find_index_by_key(&self, key: &Key) -> Option<usize> {
        self.find_child_index.as_ref().and_then(|find| find(key))
    }

    fn estimated_child_count_hint(&self) -> Option<usize> {
        self.child_count
    }

    fn estimated_child_count(&self) -> usize {
        self.child_count.unwrap_or_else(|| {
            (0..)
                .take_while(|index| (self.builder)(*index).is_some())
                .count()
        })
    }
}

/// The places of the keys among the first `scanned` children. Like Flutter,
/// a lookup reads on only up to the child it is for.
#[derive(Default)]
struct KeyIndices {
    found: HashMap<Key, usize>,
    scanned: usize,
}

impl KeyIndices {
    fn find(&mut self, children: &[Widget], key: &Key) -> Option<usize> {
        if let Some(&index) = self.found.get(key) {
            return Some(index);
        }
        for (index, child) in children.iter().enumerate().skip(self.scanned) {
            self.scanned = index + 1;
            if let Some(next) = child.key() {
                // Of children that wrongly share a key, the first has it.
                self.found.entry(next.clone()).or_insert(index);
                if next == key {
                    return Some(index);
                }
            }
        }
        None
    }
}

/// Flutter's `SliverChildListDelegate`: an explicit list of children.
#[derive(Clone)]
pub struct SliverChildListDelegate {
    children: Rc<[Widget]>,
    key_indices: Rc<RefCell<KeyIndices>>,
    wrapping: ChildWrapping,
}

impl SliverChildListDelegate {
    #[must_use]
    pub fn new(children: impl IntoIterator<Item = Widget>) -> Self {
        Self {
            children: children.into_iter().collect(),
            key_indices: Rc::default(),
            wrapping: ChildWrapping::default(),
        }
    }

    wrapping_setters!();
}

impl SliverChildDelegate for SliverChildListDelegate {
    fn build(&self, index: usize) -> Option<Widget> {
        self.children
            .get(index)
            .map(|child| self.wrapping.wrap(child.clone(), index))
    }

    fn estimated_child_count(&self) -> usize {
        self.children.len()
    }

    fn find_index_by_key(&self, key: &Key) -> Option<usize> {
        self.key_indices.borrow_mut().find(&self.children, key)
    }

    fn has_explicit_children(&self) -> bool {
        true
    }
}

/// An explicitly supplied lookup for lazy grid tiles.
pub(super) fn lazy_grid_key_lookup(
    delegate: &Rc<dyn SliverChildDelegate>,
) -> Option<super::FindChildIndex> {
    (!delegate.has_explicit_children() && delegate.can_find_index_by_key()).then(|| {
        let delegate = delegate.clone();
        Rc::new(move |key: &Key| delegate.find_index_by_key(key)) as super::FindChildIndex
    })
}

/// Keeps an unknown count or missing child visible to the render sliver.
pub(super) fn lazy_delegate_builder(
    delegate: Rc<dyn SliverChildDelegate>,
) -> (Option<usize>, super::LazyBoxBuilder) {
    let count = delegate.estimated_child_count_hint();
    let builder = super::LazyBoxBuilder::Nullable(Rc::new(move |index| delegate.build(index)))
        .recover_child_errors(false);
    (count, builder)
}
