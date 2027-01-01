//! The state of a tree view that outlives its widget.

use std::{
    cell::{Cell, RefCell},
    cmp::Ordering,
    collections::HashMap,
    fmt,
    hash::Hash,
    rc::{Rc, Weak},
};

use incular_core::{Modifiers, reactivity::DependencySource, time::Instant};
use incular_scroll::ScrollController;
use incular_widgets::{FocusNode, internal::PointerDeviceKind};

use super::{
    TreeError, TreeNode, TreePlace, TreeSelection,
    drag::DragOver,
    keyboard::Typed,
    model::{Load, Model},
    view::View,
};

type LoadChildren<K, T> = Rc<dyn Fn(&TreeController<K, T>, &K)>;

/// The nodes, the open branches, the selection and the scroll position of a
/// [`TreeView`](super::TreeView).
///
/// Create it once, outside the builder that shows the view, as with a
/// `ScrollController`. Clones share the same tree. The accessors are reactive:
/// a builder that calls [`selected`](Self::selected) rebuilds when the
/// selection changes. One controller serves one mounted view at a time.
pub struct TreeController<K, T>(pub(super) Rc<Inner<K, T>>);

pub(super) struct Inner<K, T> {
    pub model: RefCell<Model<K, T>>,
    pub mode: Cell<TreeSelection>,
    on_load: RefCell<Option<LoadChildren<K, T>>>,
    /// Which rows there are and in what order.
    pub structure: DependencySource,
    selection: DependencySource,
    /// What the nodes hold.
    values: DependencySource,
    /// One source for each row on screen, so that a change to one row
    /// rebuilds that row alone.
    rows: RefCell<HashMap<u32, DependencySource>>,
    pub scroll: ScrollController,
    pub focus: FocusNode,
    /// The row height of the mounted view.
    pub row_height: Cell<f32>,
    pub indent: Cell<f32>,
    pub rtl: Cell<bool>,
    pub hovered: Cell<Option<u32>>,
    pub focused: Cell<bool>,
    /// The part of the width that indentation may take.
    pub max_indent: Cell<f32>,
    /// The view that shows the tree now.
    pub view: RefCell<Weak<View<K, T>>>,
    /// The modifiers and the device of the last press.
    pub press: Cell<(Modifiers, PointerDeviceKind)>,
    /// The last click, which another one turns into a double click.
    pub clicked: Cell<Option<(u32, Instant)>>,
    /// Whether the focus ring shows: the focus came without the pointer, or
    /// the last input was a key.
    pub keyboard: Cell<bool>,
    /// The pointer is what asks for the focus now.
    pub by_pointer: Cell<bool>,
    /// Counts what may change the nodes that a drag takes along.
    revision: Cell<u64>,
    grabbed: RefCell<Option<Grabbed<K>>>,
    pub typed: RefCell<Typed>,
    pub drag: DragOver,
}

/// What a drag takes along, worked out once and not at every move.
struct Grabbed<K> {
    revision: u64,
    id: u32,
    keys: Rc<[K]>,
}

impl<K, T> Clone for TreeController<K, T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

/// Whether both are handles to the same tree.
impl<K, T> PartialEq for TreeController<K, T> {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl<K, T> fmt::Debug for TreeController<K, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TreeController").finish_non_exhaustive()
    }
}

impl<K: Clone + Eq + Hash + 'static, T: 'static> TreeController<K, T> {
    /// A tree of these outermost nodes.
    ///
    /// # Panics
    ///
    /// Panics if two nodes have the same key. Use [`Self::try_new`] for keys
    /// that come from outside the program.
    #[must_use]
    pub fn new(nodes: impl IntoIterator<Item = TreeNode<K, T>>) -> Self {
        Self::try_new(nodes).expect("every node of a tree has its own key")
    }

    /// Like [`Self::new`], for keys that may repeat.
    pub fn try_new(nodes: impl IntoIterator<Item = TreeNode<K, T>>) -> Result<Self, TreeError> {
        let model = Model::new(nodes.into_iter().collect())?;
        Ok(Self(Rc::new(Inner {
            model: RefCell::new(model),
            mode: Cell::default(),
            on_load: RefCell::default(),
            structure: DependencySource::default(),
            selection: DependencySource::default(),
            values: DependencySource::default(),
            rows: RefCell::default(),
            scroll: ScrollController::new(),
            focus: FocusNode::new(),
            row_height: Cell::new(0.),
            indent: Cell::default(),
            max_indent: Cell::new(f32::INFINITY),
            view: RefCell::new(Weak::new()),
            rtl: Cell::default(),
            hovered: Cell::default(),
            focused: Cell::default(),
            press: Cell::new((Modifiers::empty(), PointerDeviceKind::Unknown)),
            clicked: Cell::default(),
            keyboard: Cell::default(),
            by_pointer: Cell::default(),
            revision: Cell::default(),
            grabbed: RefCell::default(),
            typed: RefCell::default(),
            drag: DragOver::default(),
        })))
    }

    /// How many nodes can be selected. One by default.
    #[must_use]
    pub fn selection_mode(self, mode: TreeSelection) -> Self {
        self.0.mode.set(mode);
        self
    }

    /// Called with the key of a [`TreeNode::lazy`] node when it first opens.
    /// Hand its children to [`Self::set_children`], now or once a task has
    /// them. The row shows that it is loading until then.
    #[must_use]
    pub fn on_load(self, load: impl Fn(&Self, &K) + 'static) -> Self {
        self.0.on_load.replace(Some(Rc::new(load)));
        self
    }

    /// How many nodes there are, open or not.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.structure.track();
        self.0.model.borrow().len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// How many rows there are, which leaves out what is in closed branches.
    #[must_use]
    pub fn row_count(&self) -> usize {
        self.0.structure.track();
        self.0.model.borrow().rows().len()
    }

    #[must_use]
    pub fn contains(&self, key: &K) -> bool {
        self.0.structure.track();
        self.id(key).is_some()
    }

    #[must_use]
    pub fn value(&self, key: &K) -> Option<Rc<T>> {
        self.0.structure.track();
        self.0.values.track();
        let model = self.0.model.borrow();
        Some(model.slot(model.id(key)?).value.clone())
    }

    /// Replaces what a node holds and redraws its row.
    pub fn set_value(&self, key: &K, value: T) -> Result<(), TreeError> {
        let id = self.id(key).ok_or(TreeError::UnknownKey)?;
        let old = std::mem::replace(
            &mut self.0.model.borrow_mut().slot_mut(id).value,
            Rc::new(value),
        );
        drop(old);
        self.0.changed_row(id);
        self.0.values.notify();
        Ok(())
    }

    /// The key of the node that this one is under.
    #[must_use]
    pub fn parent(&self, key: &K) -> Option<K> {
        self.0.structure.track();
        let model = self.0.model.borrow();
        let parent = model.parent(model.id(key)?)?;
        Some(model.slot(parent).key.clone())
    }

    /// The keys right under a node, or the outermost ones for `None`.
    #[must_use]
    pub fn children(&self, key: Option<&K>) -> Vec<K> {
        self.0.structure.track();
        let model = self.0.model.borrow();
        let parent = match key {
            None => None,
            Some(key) => match model.id(key) {
                None => return Vec::new(),
                id => id,
            },
        };
        self.keys(model.siblings(parent), &model)
    }

    /// The keys of the rows from top to bottom.
    #[must_use]
    pub fn row_keys(&self) -> Vec<K> {
        self.0.structure.track();
        let model = self.0.model.borrow();
        self.keys(model.rows(), &model)
    }

    pub(super) fn keys(&self, ids: &[u32], model: &Model<K, T>) -> Vec<K> {
        ids.iter().map(|&id| model.slot(id).key.clone()).collect()
    }

    pub(super) fn id(&self, key: &K) -> Option<u32> {
        self.0.model.borrow().id(key)
    }

    #[must_use]
    pub fn is_expanded(&self, key: &K) -> bool {
        self.0.structure.track();
        let model = self.0.model.borrow();
        model.id(key).is_some_and(|id| model.slot(id).expanded)
    }

    /// Opens a branch. Returns whether it was closed before.
    pub fn expand(&self, key: &K) -> bool {
        self.id(key).is_some_and(|id| self.set_expanded(id, true))
    }

    /// Closes a branch. Returns whether it was open before.
    pub fn collapse(&self, key: &K) -> bool {
        self.id(key).is_some_and(|id| self.set_expanded(id, false))
    }

    /// Opens a closed branch or closes an open one. Returns whether the node
    /// is a branch.
    pub fn toggle(&self, key: &K) -> bool {
        self.id(key).is_some_and(|id| self.toggle_id(id))
    }

    pub(super) fn toggle_id(&self, id: u32) -> bool {
        let expanded = self.0.model.borrow().slot(id).expanded;
        self.set_expanded(id, !expanded)
    }

    pub(super) fn set_expanded(&self, id: u32, expanded: bool) -> bool {
        let (load, moved) = {
            let mut model = self.0.model.borrow_mut();
            let active = model.active;
            if !model.set_expanded(id, expanded) {
                return false;
            }
            let moved = model.active != active;
            let slot = model.slot_mut(id);
            let load = (expanded && slot.load == Load::Unloaded).then(|| {
                slot.load = Load::Loading;
                slot.key.clone()
            });
            (load, moved)
        };
        self.0.structure.notify();
        if moved {
            self.0.selection.notify();
        }
        if let Some(key) = load {
            let callback = self.0.on_load.borrow().clone();
            if let Some(callback) = callback {
                callback(self, &key);
            }
        }
        true
    }

    /// Opens every branch whose children are loaded.
    pub fn expand_all(&self) {
        self.set_all_expanded(true);
    }

    /// Closes every branch.
    pub fn collapse_all(&self) {
        self.set_all_expanded(false);
    }

    fn set_all_expanded(&self, expanded: bool) {
        let moved = {
            let mut model = self.0.model.borrow_mut();
            let active = model.active;
            model.set_all_expanded(expanded);
            model.active != active
        };
        self.0.structure.notify();
        if moved {
            self.0.selection.notify();
        }
    }

    /// Gives a node these children in place of the ones it has. This is also
    /// how the children of a [`TreeNode::lazy`] node arrive; nodes that were
    /// put into it before then stay, after the loaded ones.
    ///
    /// A node whose key returns, wherever under this one, keeps its place on
    /// screen, its selection and whether it is open. If it returns as a lazy
    /// node, it also keeps the children it has loaded. So a new listing of a
    /// folder can simply replace the old one.
    pub fn set_children(
        &self,
        key: &K,
        children: impl IntoIterator<Item = TreeNode<K, T>>,
    ) -> Result<(), TreeError> {
        let children = children.into_iter().collect();
        self.edit(|model| {
            let id = model.id(key).ok_or(TreeError::UnknownKey)?;
            model.set_children(Some(id), children)
        })
        .map(drop)
    }

    /// Replaces the outermost nodes, and with them the whole tree. Nodes
    /// whose keys return keep their state, as in [`Self::set_children`].
    pub fn set_nodes(
        &self,
        nodes: impl IntoIterator<Item = TreeNode<K, T>>,
    ) -> Result<(), TreeError> {
        let nodes = nodes.into_iter().collect();
        self.edit(|model| model.set_children(None, nodes)).map(drop)
    }

    /// Sorts the children right under a node, or the outermost nodes for
    /// `None`, by what they hold. Equal ones keep their order.
    pub fn sort_children(
        &self,
        key: Option<&K>,
        compare: impl Fn(&T, &T) -> Ordering,
    ) -> Result<(), TreeError> {
        let (parent, mut children) = {
            let model = self.0.model.borrow();
            let parent = match key {
                Some(key) => Some(model.id(key).ok_or(TreeError::UnknownKey)?),
                None => None,
            };
            let children: Vec<(u32, Rc<T>)> = model
                .siblings(parent)
                .iter()
                .map(|&id| (id, model.slot(id).value.clone()))
                .collect();
            (parent, children)
        };
        children.sort_by(|(_, a), (_, b)| compare(a, b));
        let order = children.into_iter().map(|(id, _)| id).collect();
        self.edit(|model| {
            if parent.is_none_or(|parent| model.get(parent).is_some()) {
                model.arrange(parent, order);
            }
            Ok(())
        })
    }

    /// Says that the children of a lazy node could not be loaded. The node
    /// closes, and opening it again asks once more.
    pub fn load_failed(&self, key: &K) -> Result<(), TreeError> {
        self.edit(|model| {
            let id = model.id(key).ok_or(TreeError::UnknownKey)?;
            if model.slot(id).load == Load::Loading {
                model.slot_mut(id).load = Load::Unloaded;
                model.set_expanded(id, false);
            }
            Ok(())
        })
    }

    /// Adds a node, with everything under it.
    pub fn insert(&self, node: TreeNode<K, T>, place: &TreePlace<K>) -> Result<(), TreeError> {
        self.insert_all([node], place)
    }

    /// Adds several nodes in a row, or none if one of them is refused.
    pub fn insert_all(
        &self,
        nodes: impl IntoIterator<Item = TreeNode<K, T>>,
        place: &TreePlace<K>,
    ) -> Result<(), TreeError> {
        let nodes = nodes.into_iter().collect();
        self.edit(|model| model.insert(nodes, place))
    }

    /// Takes a node out and returns it with everything under it, ready to go
    /// into another tree.
    pub fn remove(&self, key: &K) -> Result<TreeNode<K, T>, TreeError> {
        self.edit(|model| {
            let id = model.id(key).ok_or(TreeError::UnknownKey)?;
            Ok(model.remove(&[id]).remove(0))
        })
    }

    /// Takes several nodes out at once, such as the selected ones, and
    /// returns them from top to bottom. A node under another one of `keys`
    /// comes inside that one.
    pub fn remove_all(&self, keys: &[K]) -> Result<Vec<TreeNode<K, T>>, TreeError> {
        self.edit(|model| {
            let ids = keys
                .iter()
                .map(|key| model.id(key).ok_or(TreeError::UnknownKey))
                .collect::<Result<Vec<_>, _>>()?;
            let ids = topmost(model, ids);
            Ok(model.remove(&ids))
        })
    }

    /// Moves nodes to a place, in the order they have in the tree. A node
    /// under another one of `keys` moves along with that one.
    pub fn move_to(&self, keys: &[K], place: &TreePlace<K>) -> Result<(), TreeError> {
        self.edit(|model| {
            let ids = keys
                .iter()
                .map(|key| model.id(key).ok_or(TreeError::UnknownKey))
                .collect::<Result<Vec<_>, _>>()?;
            let ids = topmost(model, ids);
            model.move_nodes(&ids, place)
        })
    }

    fn edit<R>(
        &self,
        change: impl FnOnce(&mut Model<K, T>) -> Result<R, TreeError>,
    ) -> Result<R, TreeError> {
        let (result, selection_changed) = {
            let mut model = self.0.model.borrow_mut();
            let (selected, active) = (model.selected.len(), model.active);
            let showed = active.is_some_and(|id| model.row(id).is_some());
            let result = change(&mut model)?;
            if showed {
                model.show_active();
            }
            let same = model.selected.len() == selected && model.active == active;
            (result, !same)
        };
        self.0.touch();
        self.0.structure.notify();
        if selection_changed {
            self.0.selection.notify();
        }
        Ok(result)
    }

    /// The selected keys from top to bottom, including those in closed
    /// branches.
    #[must_use]
    pub fn selected(&self) -> Vec<K> {
        self.0.selection.track();
        let model = self.0.model.borrow();
        let mut ids: Vec<u32> = model.selected.iter().copied().collect();
        model.sort(&mut ids);
        self.keys(&ids, &model)
    }

    #[must_use]
    pub fn is_selected(&self, key: &K) -> bool {
        self.0.selection.track();
        let model = self.0.model.borrow();
        model.id(key).is_some_and(|id| model.selected.contains(&id))
    }

    /// Selects these nodes in place of the ones selected now, and makes the
    /// last one the row that the keyboard acts on. Unknown keys are ignored,
    /// and a tree with [`TreeSelection::Single`] keeps only the last.
    pub fn select<'a>(&self, keys: impl IntoIterator<Item = &'a K>)
    where
        K: 'a,
    {
        let mut ids: Vec<u32> = {
            let model = self.0.model.borrow();
            keys.into_iter().filter_map(|key| model.id(key)).collect()
        };
        match self.0.mode.get() {
            TreeSelection::None => return,
            TreeSelection::Single => {
                ids.drain(..ids.len().saturating_sub(1));
            }
            TreeSelection::Multiple => {}
        }
        if let Some(&last) = ids.last() {
            self.0.set_active(Some(last));
            self.0.model.borrow_mut().anchor = Some(last);
        }
        self.0.set_selection(ids);
    }

    /// Adds a node to the selection, or takes it out. With
    /// [`TreeSelection::Multiple`] the others stay selected, so this is what a
    /// checkbox in a row or a menu entry calls on a touch screen, which has no
    /// Ctrl key.
    pub fn toggle_selected(&self, key: &K) {
        let Some(id) = self.id(key) else { return };
        let mode = self.0.mode.get();
        if mode == TreeSelection::None {
            return;
        }
        let ids = {
            let mut model = self.0.model.borrow_mut();
            model.anchor = Some(id);
            model.toggled(id, mode == TreeSelection::Multiple)
        };
        self.0.set_active(Some(id));
        self.0.set_selection(ids);
    }

    pub fn clear_selection(&self) {
        self.0.set_selection(Vec::new());
    }

    /// The row that the keyboard acts on.
    #[must_use]
    pub fn active(&self) -> Option<K> {
        self.0.selection.track();
        let model = self.0.model.borrow();
        model.active.map(|id| model.slot(id).key.clone())
    }

    /// Opens the branches around a node and scrolls until its row shows.
    pub fn reveal(&self, key: &K) -> Result<(), TreeError> {
        let id = self.id(key).ok_or(TreeError::UnknownKey)?;
        let mut parents = Vec::new();
        {
            let model = self.0.model.borrow();
            let mut next = model.parent(id);
            while let Some(parent) = next {
                parents.push((parent, model.slot(parent).generation));
                next = model.parent(parent);
            }
        }
        let mut opened = false;
        for &(parent, generation) in parents.iter().rev() {
            // A loader that answers at once may have replaced the rest.
            if self.is_live(parent, generation) {
                opened |= self.set_expanded(parent, true);
            }
        }
        let id = self.id(key).ok_or(TreeError::UnknownKey)?;
        self.0.scroll_to(id, opened);
        Ok(())
    }

    /// Gives the tree the keyboard focus, on this row if it shows.
    pub fn focus(&self, key: &K) {
        let id = self
            .id(key)
            .filter(|&id| self.0.model.borrow().row(id).is_some());
        if id.is_some() {
            self.0.set_active(id);
        }
        self.0.focus.request_focus();
    }

    /// The scroll position, to share or to save.
    #[must_use]
    pub fn scroll(&self) -> &ScrollController {
        &self.0.scroll
    }

    /// The keyboard focus of the whole tree.
    #[must_use]
    pub fn focus_node(&self) -> &FocusNode {
        &self.0.focus
    }

    /// Whether an ID still stands for the node it was taken from. Ask again
    /// after every call to the application, which may change the tree.
    pub(super) fn is_live(&self, id: u32, generation: u32) -> bool {
        let model = self.0.model.borrow();
        model.get(id).is_some_and(|s| s.generation == generation)
    }

    /// The keys of [`Self::grabbed`].
    pub(super) fn grabbed_keys(&self, id: u32) -> Rc<[K]> {
        let revision = self.0.revision.get();
        if let Some(known) = &*self.0.grabbed.borrow()
            && (known.revision, known.id) == (revision, id)
        {
            return known.keys.clone();
        }
        let ids = self.grabbed(id);
        let keys: Rc<[K]> = self.keys(&ids, &self.0.model.borrow()).into();
        self.0.grabbed.replace(Some(Grabbed {
            revision,
            id,
            keys: keys.clone(),
        }));
        keys
    }

    /// What moves when the user takes hold of a node: every selected node if
    /// it is one of them, else the node alone.
    pub(super) fn grabbed(&self, id: u32) -> Vec<u32> {
        let model = self.0.model.borrow();
        if model.selected.contains(&id) {
            topmost(&model, model.selected.iter().copied().collect())
        } else {
            vec![id]
        }
    }
}

/// Sorts nodes from top to bottom without those under another one.
fn topmost<K: Clone + Eq + Hash, T>(model: &Model<K, T>, ids: Vec<u32>) -> Vec<u32> {
    let all: std::collections::HashSet<u32> = ids.into_iter().collect();
    let mut top: Vec<u32> = all
        .iter()
        .copied()
        .filter(|&id| {
            let mut next = model.parent(id);
            while let Some(parent) = next {
                if all.contains(&parent) {
                    return false;
                }
                next = model.parent(parent);
            }
            true
        })
        .collect();
    model.sort(&mut top);
    top
}

impl<K: Clone + Eq + Hash, T> Inner<K, T> {
    /// Forgets what was worked out from the nodes and the selection.
    fn touch(&self) {
        self.revision.set(self.revision.get().wrapping_add(1));
        self.grabbed.take();
    }

    /// How far in a row of this depth starts. Deep rows stop moving in, so
    /// that a narrow tree still shows their text.
    pub fn indent_of(&self, depth: u16) -> f32 {
        (f32::from(depth) * self.indent.get()).min(self.max_indent.get())
    }

    /// Rebuilds the current builder when this row changes.
    pub fn track_row(&self, id: u32) {
        let mut rows = self.rows.borrow_mut();
        // Rows that scrolled away leave their source behind. Sweep them out
        // now and then, so that the map stays as small as the screen.
        if rows.len() >= 256 && !rows.contains_key(&id) {
            rows.retain(|_, source| source.subscriber_count() > 0);
        }
        rows.entry(id).or_default().track();
    }

    pub fn changed_row(&self, id: u32) {
        let source = self.rows.borrow().get(&id).cloned();
        if let Some(source) = source {
            source.notify();
        }
    }

    pub fn set_hovered(&self, id: Option<u32>) {
        let old = self.hovered.replace(id);
        if old != id {
            for id in [old, id].into_iter().flatten() {
                self.changed_row(id);
            }
        }
    }

    /// Redraws the rows on screen that show a selection or a focus.
    pub fn changed_marked_rows(&self) {
        let changed: Vec<DependencySource> = {
            let model = self.model.borrow();
            self.rows
                .borrow()
                .iter()
                .filter(|(id, _)| model.active == Some(**id) || model.selected.contains(id))
                .map(|(_, source)| source.clone())
                .collect()
        };
        for source in changed {
            source.notify();
        }
    }

    /// Moves the keyboard to a row and redraws the two rows it concerns.
    pub fn set_active(&self, id: Option<u32>) {
        let old = std::mem::replace(&mut self.model.borrow_mut().active, id);
        if old == id {
            return;
        }
        for id in [old, id].into_iter().flatten() {
            self.changed_row(id);
        }
        self.selection.notify();
    }

    /// Replaces the selection and redraws the rows that differ.
    pub fn set_selection(&self, ids: Vec<u32>) {
        let new: std::collections::HashSet<u32> = ids.into_iter().collect();
        let old = {
            let mut model = self.model.borrow_mut();
            if model.selected == new {
                return;
            }
            std::mem::replace(&mut model.selected, new)
        };
        self.touch();
        // Only rows on screen have a source, and they are few.
        let changed: Vec<DependencySource> = {
            let model = self.model.borrow();
            self.rows
                .borrow()
                .iter()
                .filter(|(id, _)| old.contains(id) != model.selected.contains(id))
                .map(|(_, source)| source.clone())
                .collect()
        };
        for source in changed {
            source.notify();
        }
        self.selection.notify();
    }

    /// Scrolls just far enough to show a row. `pending` says that rows were
    /// added in this turn, so the list has yet to grow to its new height.
    pub fn scroll_to(&self, id: u32, pending: bool) {
        let Some(row) = self.model.borrow().row(id) else {
            return;
        };
        let height = self.row_height.get();
        let top = row as f32 * height;
        let offset = self.scroll.offset();
        let viewport = self.scroll.viewport_extent();
        let target = if top < offset || viewport < height {
            top
        } else if top + height > offset + viewport {
            top + height - viewport
        } else {
            return;
        };
        if pending {
            self.scroll.deferred_jump_to(target);
        } else {
            self.scroll.jump_to(target);
        }
    }
}
