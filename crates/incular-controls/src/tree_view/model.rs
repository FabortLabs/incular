//! The nodes behind a tree view: an arena, plus the open rows in order.

use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    hash::Hash,
    rc::Rc,
};

/// The arena index that stands for "no node".
const NONE: u32 = u32::MAX;

/// A node to put in a [`TreeController`](super::TreeController), with
/// everything under it.
///
/// The key names the node for good: it is how the application refers to it,
/// and how a row keeps its state while the tree around it changes. A file
/// path or a database ID is a good key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeNode<K, T> {
    pub(super) key: K,
    pub(super) value: Rc<T>,
    children: Nested<K, T>,
    pub(super) expanded: bool,
    pub(super) lazy: bool,
}

/// The nodes under one node. They drop without recursion, so that a tree from
/// a file can be deeper than the stack allows.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Nested<K, T>(Vec<TreeNode<K, T>>);

impl<K, T> Drop for Nested<K, T> {
    fn drop(&mut self) {
        let mut pending = std::mem::take(&mut self.0);
        while let Some(mut node) = pending.pop() {
            pending.append(&mut node.children.0);
        }
    }
}

impl<K, T> TreeNode<K, T> {
    #[must_use]
    pub fn new(key: K, value: T) -> Self {
        Self {
            key,
            value: Rc::new(value),
            children: Nested(Vec::new()),
            expanded: false,
            lazy: false,
        }
    }

    /// A node whose children are not known yet. It shows as a branch, and
    /// opening it for the first time asks
    /// [`TreeController::on_load`](super::TreeController::on_load) for them.
    #[must_use]
    pub fn lazy(key: K, value: T) -> Self {
        Self {
            lazy: true,
            ..Self::new(key, value)
        }
    }

    /// Adds nodes under this one.
    #[must_use]
    pub fn children(mut self, children: impl IntoIterator<Item = Self>) -> Self {
        self.children.0.extend(children);
        self.lazy = false;
        self
    }

    /// Whether the children show from the start. A lazy node ignores this,
    /// since it has none to show.
    #[must_use]
    pub fn expanded(mut self, expanded: bool) -> Self {
        self.expanded = expanded;
        self
    }

    #[must_use]
    pub fn key(&self) -> &K {
        &self.key
    }

    #[must_use]
    pub fn value(&self) -> &T {
        &self.value
    }

    #[must_use]
    pub fn child_nodes(&self) -> &[Self] {
        &self.children.0
    }
}

/// Where a node goes in a tree.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum TreePlace<K> {
    /// Beside this node, just above it.
    Before(K),
    /// Beside this node, just below it and everything under it.
    After(K),
    /// Under this node, after the children it has.
    Inside(K),
    /// At the end of the tree's outermost nodes.
    End,
}

/// Why a tree refused a change. The tree stays as it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum TreeError {
    #[error("the tree has no node with that key")]
    UnknownKey,
    #[error("the tree already has a node with that key")]
    DuplicateKey,
    #[error("a node cannot move into itself or into a node under it")]
    IntoItself,
}

/// Whether the children of a node are in the tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Load {
    Ready,
    Unloaded,
    Loading,
}

pub(super) struct Slot<K, T> {
    pub key: K,
    pub value: Rc<T>,
    pub children: Vec<u32>,
    parent: u32,
    /// The place among the siblings.
    pub index: u32,
    pub depth: u16,
    pub expanded: bool,
    pub load: Load,
    /// Tells a reused arena slot from the node it held before, in any tree.
    pub generation: u32,
}

fn next_generation() -> u32 {
    thread_local! {
        static NEXT: Cell<u32> = const { Cell::new(0) };
    }
    NEXT.with(|next| {
        let generation = next.get();
        next.set(generation.wrapping_add(1));
        generation
    })
}

/// The slots that a change emptied. They hold the application's values, so
/// they must drop after the borrow of the model ends.
pub(super) type Removed<K, T> = Vec<Slot<K, T>>;

impl<K, T> Slot<K, T> {
    pub fn is_branch(&self) -> bool {
        !self.children.is_empty() || self.load != Load::Ready
    }
}

pub(super) struct Model<K, T> {
    slots: Vec<Option<Slot<K, T>>>,
    free: Vec<u32>,
    ids: HashMap<K, u32>,
    roots: Vec<u32>,
    /// The nodes whose ancestors are all open, from top to bottom.
    rows: Vec<u32>,
    /// The row of each arena slot, or [`NONE`].
    row_of: Vec<u32>,
    pub selected: HashSet<u32>,
    /// The row that the keyboard acts on.
    pub active: Option<u32>,
    /// Where a range selection starts.
    pub anchor: Option<u32>,
}

impl<K: Clone + Eq + Hash, T> Model<K, T> {
    pub fn new(nodes: Vec<TreeNode<K, T>>) -> Result<Self, TreeError> {
        let mut model = Self {
            slots: Vec::new(),
            free: Vec::new(),
            ids: HashMap::new(),
            roots: Vec::new(),
            rows: Vec::new(),
            row_of: Vec::new(),
            selected: HashSet::new(),
            active: None,
            anchor: None,
        };
        model.check_new_keys(&nodes)?;
        model.attach_all(nodes, None, 0);
        Ok(model)
    }

    pub fn len(&self) -> usize {
        self.ids.len()
    }

    pub fn rows(&self) -> &[u32] {
        &self.rows
    }

    pub fn row(&self, id: u32) -> Option<usize> {
        let row = *self.row_of.get(id as usize)?;
        (row != NONE).then_some(row as usize)
    }

    pub fn id(&self, key: &K) -> Option<u32> {
        self.ids.get(key).copied()
    }

    pub fn get(&self, id: u32) -> Option<&Slot<K, T>> {
        self.slots.get(id as usize)?.as_ref()
    }

    /// The node behind an ID the model itself handed out.
    pub fn slot(&self, id: u32) -> &Slot<K, T> {
        self.get(id).expect("a tree ID refers to a live node")
    }

    pub fn slot_mut(&mut self, id: u32) -> &mut Slot<K, T> {
        self.slots[id as usize]
            .as_mut()
            .expect("a tree ID refers to a live node")
    }

    pub fn parent(&self, id: u32) -> Option<u32> {
        let parent = self.slot(id).parent;
        (parent != NONE).then_some(parent)
    }

    /// The selection with one node added or taken out.
    pub fn toggled(&self, id: u32, multiple: bool) -> Vec<u32> {
        let kept = |&old: &u32| old != id && multiple;
        let mut ids: Vec<u32> = self.selected.iter().copied().filter(kept).collect();
        if !self.selected.contains(&id) {
            ids.push(id);
        }
        ids
    }

    /// The children of a node, or the outermost nodes.
    pub fn siblings(&self, parent: Option<u32>) -> &[u32] {
        parent.map_or(&self.roots, |parent| &self.slot(parent).children)
    }

    fn siblings_mut(&mut self, parent: Option<u32>) -> &mut Vec<u32> {
        match parent {
            Some(parent) => &mut self.slot_mut(parent).children,
            None => &mut self.roots,
        }
    }

    /// Whether `id` is `ancestor` or somewhere under it.
    pub fn is_within(&self, id: u32, ancestor: u32) -> bool {
        let mut next = Some(id);
        while let Some(id) = next {
            if id == ancestor {
                return true;
            }
            next = self.parent(id);
        }
        false
    }

    /// The place among the siblings on every level, which sorts nodes from
    /// top to bottom whether or not they show.
    fn path(&self, id: u32) -> Vec<u32> {
        let mut path = Vec::new();
        let mut next = Some(id);
        while let Some(id) = next {
            path.push(self.slot(id).index);
            next = self.parent(id);
        }
        path.reverse();
        path
    }

    /// Sorts nodes from top to bottom.
    pub fn sort(&self, ids: &mut [u32]) {
        if ids.iter().all(|&id| self.row(id).is_some()) {
            ids.sort_unstable_by_key(|&id| self.row(id));
        } else {
            ids.sort_by_cached_key(|&id| self.path(id));
        }
    }

    /// Opens or closes a branch. Returns whether that changed anything.
    pub fn set_expanded(&mut self, id: u32, expanded: bool) -> bool {
        let slot = self.slot_mut(id);
        if slot.expanded == expanded || (expanded && !slot.is_branch()) {
            return false;
        }
        slot.expanded = expanded;
        if expanded {
            self.show_children(id);
        } else {
            self.hide_children(id);
            // The keyboard stays on something that shows.
            if self.active.is_some_and(|active| self.is_within(active, id)) {
                self.active = Some(id);
            }
        }
        true
    }

    /// Keeps the keyboard on something that shows after the active node went
    /// into a closed branch.
    pub fn show_active(&mut self) {
        while let Some(id) = self.active.filter(|&id| self.row(id).is_none()) {
            self.active = self.parent(id);
        }
    }

    /// Opens or closes every loaded branch at once.
    pub fn set_all_expanded(&mut self, expanded: bool) {
        for slot in self.slots.iter_mut().flatten() {
            // A branch that is loading opens for good once it is loaded.
            slot.expanded = expanded
                && (!slot.children.is_empty() || (slot.expanded && slot.load == Load::Loading));
        }
        if !expanded {
            self.active = self.active.map(|mut id| {
                while let Some(parent) = self.parent(id) {
                    id = parent;
                }
                id
            });
        }
        self.rebuild_rows();
    }

    fn rebuild_rows(&mut self) {
        self.row_of.fill(NONE);
        let mut rows = std::mem::take(&mut self.rows);
        rows.clear();
        for &root in &self.roots {
            self.collect_open(root, &mut rows);
        }
        self.rows = rows;
        self.number_rows(0);
    }

    /// Appends a node and everything under it that is open.
    fn collect_open(&self, id: u32, out: &mut Vec<u32>) {
        let mut pending = vec![id];
        while let Some(id) = pending.pop() {
            out.push(id);
            let slot = self.slot(id);
            if slot.expanded {
                pending.extend(slot.children.iter().rev());
            }
        }
    }

    fn number_rows(&mut self, from: usize) {
        for (row, &id) in self.rows.iter().enumerate().skip(from) {
            self.row_of[id as usize] = row as u32;
        }
    }

    fn show_children(&mut self, id: u32) {
        let Some(row) = self.row(id) else { return };
        let mut open = Vec::new();
        for &child in &self.slot(id).children {
            self.collect_open(child, &mut open);
        }
        self.rows.splice(row + 1..row + 1, open);
        self.number_rows(row + 1);
    }

    /// The row after the last one under the node in `row`.
    fn end_of_branch(&self, row: usize) -> usize {
        let depth = self.slot(self.rows[row]).depth;
        self.rows[row + 1..]
            .iter()
            .position(|&id| self.slot(id).depth <= depth)
            .map_or(self.rows.len(), |count| row + 1 + count)
    }

    fn hide_children(&mut self, id: u32) {
        if let Some(row) = self.row(id) {
            self.hide_rows(row + 1, self.end_of_branch(row));
        }
    }

    fn hide_rows(&mut self, start: usize, end: usize) {
        for id in self.rows.drain(start..end) {
            self.row_of[id as usize] = NONE;
        }
        self.number_rows(start);
    }

    /// Resolves a place to a parent and an index among its children.
    pub fn resolve(&self, place: &TreePlace<K>) -> Result<(Option<u32>, usize), TreeError> {
        let find = |key: &K| self.id(key).ok_or(TreeError::UnknownKey);
        Ok(match place {
            TreePlace::Before(key) => {
                let id = find(key)?;
                (self.parent(id), self.slot(id).index as usize)
            }
            TreePlace::After(key) => {
                let id = find(key)?;
                (self.parent(id), self.slot(id).index as usize + 1)
            }
            TreePlace::Inside(key) => {
                let id = find(key)?;
                (Some(id), self.slot(id).children.len())
            }
            TreePlace::End => (None, self.roots.len()),
        })
    }

    pub fn insert(
        &mut self,
        nodes: Vec<TreeNode<K, T>>,
        place: &TreePlace<K>,
    ) -> Result<(), TreeError> {
        let (parent, index) = self.resolve(place)?;
        self.check_new_keys(&nodes)?;
        self.attach_all(nodes, parent, index);
        Ok(())
    }

    /// Replaces the children of a node, which also ends its loading, or the
    /// outermost nodes. Nodes whose keys return keep their identity, and with
    /// it their state.
    pub fn set_children(
        &mut self,
        parent: Option<u32>,
        children: Vec<TreeNode<K, T>>,
    ) -> Result<Removed<K, T>, TreeError> {
        let named = self.check_keys(&children, &|existing| {
            parent.is_some_and(|id| existing == id || !self.is_within(existing, id))
        })?;
        let fallbacks = self.fallbacks();
        // What was put into a branch before its children were known stays.
        let loading = parent.is_some_and(|id| self.slot(id).load != Load::Ready);
        let shows = parent.is_none_or(|id| self.slot(id).expanded && self.row(id).is_some());
        if let Some(id) = parent.filter(|_| shows) {
            self.hide_children(id);
        }

        let before = self.siblings(parent).to_vec();
        let mut old = Vec::new();
        for &child in &before {
            self.collect_all(child, &mut old);
        }
        let returning: HashSet<u32> = named.iter().filter_map(|key| self.id(key)).collect();
        let mut placed = HashSet::new();
        let depth = parent.map_or(0, |id| self.slot(id).depth.saturating_add(1));
        let mut ids = self.place(children, parent, depth, &returning, &mut placed);
        if loading {
            for child in before {
                if !returning.contains(&child) {
                    self.keep_branch(child, &returning, &mut placed);
                    ids.push(child);
                }
            }
        }
        if let Some(id) = parent {
            let slot = self.slot_mut(id);
            slot.load = Load::Ready;
            slot.expanded &= !ids.is_empty();
        }
        *self.siblings_mut(parent) = ids;
        self.number_siblings(parent, 0);
        old.retain(|id| !placed.contains(id));
        let removed = old.into_iter().map(|id| self.free_slot(id)).collect();

        match parent {
            None => self.rebuild_rows(),
            Some(id) if shows && self.slot(id).expanded => self.show_children(id),
            Some(_) => {}
        }
        self.settle(&fallbacks);
        Ok(removed)
    }

    /// Stores nodes and everything under them. Nodes whose keys the tree has
    /// take over what is stored. Returns the outermost ones, not yet linked.
    fn place(
        &mut self,
        nodes: Vec<TreeNode<K, T>>,
        parent: Option<u32>,
        depth: u16,
        returning: &HashSet<u32>,
        placed: &mut HashSet<u32>,
    ) -> Vec<u32> {
        let mut top = Vec::new();
        let mut pending = vec![(nodes, parent, depth)];
        let mut first = true;
        while let Some((nodes, parent, depth)) = pending.pop() {
            let mut ids = Vec::with_capacity(nodes.len());
            for (index, mut node) in nodes.into_iter().enumerate() {
                let children = std::mem::take(&mut node.children.0);
                let lazy = node.lazy;
                let id = self.store(node, parent, depth, index as u32, !children.is_empty());
                placed.insert(id);
                ids.push(id);
                if lazy && children.is_empty() {
                    // A node that is loaded already stays so. Its own nodes
                    // stay too, except for those that are named elsewhere.
                    self.keep_branch(id, returning, placed);
                } else {
                    pending.push((children, Some(id), depth.saturating_add(1)));
                }
            }
            if first {
                top = ids;
                first = false;
            } else if let Some(parent) = parent {
                self.slot_mut(parent).children = ids;
            }
        }
        top
    }

    /// Stores one node without its children.
    fn store(
        &mut self,
        node: TreeNode<K, T>,
        parent: Option<u32>,
        depth: u16,
        index: u32,
        branch: bool,
    ) -> u32 {
        let parent = parent.unwrap_or(NONE);
        if let Some(id) = self.id(&node.key) {
            let slot = self.slot_mut(id);
            slot.value = node.value;
            (slot.parent, slot.depth, slot.index) = (parent, depth, index);
            if !node.lazy {
                slot.load = Load::Ready;
                slot.expanded =
                    branch && (slot.expanded || (slot.children.is_empty() && node.expanded));
            } else if branch {
                slot.load = Load::Unloaded;
            }
            return id;
        }
        let id = self.free.pop().unwrap_or_else(|| {
            self.slots.push(None);
            self.row_of.push(NONE);
            u32::try_from(self.slots.len() - 1).expect("a tree holds fewer than 2^32 nodes")
        });
        self.ids.insert(node.key.clone(), id);
        self.slots[id as usize] = Some(Slot {
            key: node.key,
            value: node.value,
            children: Vec::new(),
            parent,
            index,
            depth,
            expanded: node.expanded && branch,
            load: if node.lazy {
                Load::Unloaded
            } else {
                Load::Ready
            },
            generation: next_generation(),
        });
        id
    }

    /// Keeps a stored branch as it is, without the nodes that go elsewhere.
    fn keep_branch(&mut self, id: u32, returning: &HashSet<u32>, placed: &mut HashSet<u32>) {
        let depth = self
            .parent(id)
            .map_or(0, |parent| self.slot(parent).depth.saturating_add(1));
        let mut pending = vec![(id, depth)];
        while let Some((id, depth)) = pending.pop() {
            placed.insert(id);
            let slot = self.slot_mut(id);
            slot.depth = depth;
            slot.children.retain(|child| !returning.contains(child));
            slot.expanded &= slot.is_branch();
            let children = slot.children.clone();
            self.number_siblings(Some(id), 0);
            pending.extend(children.into_iter().map(|id| (id, depth.saturating_add(1))));
        }
    }

    fn check_new_keys(&self, nodes: &[TreeNode<K, T>]) -> Result<(), TreeError> {
        self.check_keys(nodes, &|_| true).map(|_| ())
    }

    /// Returns every key in `nodes` if none repeats or is `taken`.
    fn check_keys(
        &self,
        nodes: &[TreeNode<K, T>],
        taken: &dyn Fn(u32) -> bool,
    ) -> Result<HashSet<K>, TreeError> {
        let mut seen = HashSet::new();
        let mut pending = vec![nodes];
        while let Some(nodes) = pending.pop() {
            for node in nodes {
                if self.id(&node.key).is_some_and(taken) || !seen.insert(node.key.clone()) {
                    return Err(TreeError::DuplicateKey);
                }
                pending.push(&node.children.0);
            }
        }
        Ok(seen)
    }

    fn attach_all(&mut self, nodes: Vec<TreeNode<K, T>>, parent: Option<u32>, index: usize) {
        let depth = parent.map_or(0, |parent| self.slot(parent).depth.saturating_add(1));
        let ids = self.place(nodes, parent, depth, &HashSet::new(), &mut HashSet::new());
        self.link(&ids, parent, index);
    }

    /// Appends a node and everything under it, parents first.
    fn collect_all(&self, id: u32, out: &mut Vec<u32>) {
        let mut pending = vec![id];
        while let Some(id) = pending.pop() {
            out.push(id);
            pending.extend(self.slot(id).children.iter().rev());
        }
    }

    /// Puts the children of a node, or the outermost nodes, in this order.
    /// Does nothing if they are no longer the same nodes.
    pub fn arrange(&mut self, parent: Option<u32>, order: Vec<u32>) {
        let mut sorted = order.clone();
        let mut present = self.siblings(parent).to_vec();
        sorted.sort_unstable();
        present.sort_unstable();
        if sorted != present {
            return;
        }
        *self.siblings_mut(parent) = order;
        self.number_siblings(parent, 0);
        self.rebuild_rows();
    }

    /// Puts stored nodes among the children of `parent` and shows them if
    /// the parent is open.
    fn link(&mut self, ids: &[u32], parent: Option<u32>, index: usize) {
        let shows =
            parent.is_none_or(|parent| self.slot(parent).expanded && self.row(parent).is_some());
        let row = shows.then(|| match self.siblings(parent).get(index) {
            Some(&next) => self.row(next).expect("a sibling of a visible node shows"),
            None => parent
                .and_then(|parent| self.row(parent))
                .map_or(self.rows.len(), |row| self.end_of_branch(row)),
        });
        self.siblings_mut(parent)
            .splice(index..index, ids.iter().copied());
        self.number_siblings(parent, index);
        if let Some(row) = row {
            let mut open = Vec::new();
            for &id in ids {
                self.collect_open(id, &mut open);
            }
            self.rows.splice(row..row, open);
            self.number_rows(row);
        }
    }

    fn number_siblings(&mut self, parent: Option<u32>, from: usize) {
        for index in from..self.siblings(parent).len() {
            let id = self.siblings(parent)[index];
            self.slot_mut(id).index = index as u32;
        }
    }

    /// Takes nodes out of their parents, which are the topmost of their
    /// branches. They stay in the arena, and the rows are out of date.
    fn unlink_all(&mut self, ids: &[u32]) {
        let gone: HashSet<u32> = ids.iter().copied().collect();
        let parents: HashSet<Option<u32>> = ids.iter().map(|&id| self.parent(id)).collect();
        for parent in parents {
            self.siblings_mut(parent).retain(|id| !gone.contains(id));
            self.number_siblings(parent, 0);
            if let Some(parent) = parent {
                let slot = self.slot_mut(parent);
                slot.expanded &= slot.is_branch();
            }
        }
    }

    /// Takes nodes out with everything under them. None of them may be under
    /// another one.
    pub fn remove(&mut self, ids: &[u32]) -> Vec<TreeNode<K, T>> {
        let fallbacks = self.fallbacks();
        self.unlink_all(ids);
        let removed = ids.iter().map(|&id| self.take_branch(id)).collect();
        self.rebuild_rows();
        self.settle(&fallbacks);
        removed
    }

    /// Where the keyboard goes if its row goes away, best first: the next
    /// siblings, the ones before, and the same around each parent.
    fn fallbacks(&self) -> Vec<u32> {
        let mut found = Vec::new();
        let mut next = self.active;
        while let Some(id) = next {
            let parent = self.parent(id);
            let siblings = self.siblings(parent);
            let index = self.slot(id).index as usize;
            found.extend(&siblings[index..]);
            found.extend(siblings[..index].iter().rev());
            next = parent;
        }
        found
    }

    /// Gives the keyboard to the first of these that is left.
    fn settle(&mut self, fallbacks: &[u32]) {
        if !fallbacks.is_empty() {
            self.active = fallbacks
                .iter()
                .copied()
                .find(|&id| self.get(id).is_some())
                .or(self.rows.first().copied());
        }
    }

    /// Empties the slot of an unlinked node.
    fn free_slot(&mut self, id: u32) -> Slot<K, T> {
        let slot = self.slots[id as usize]
            .take()
            .expect("a tree ID refers to a live node");
        self.ids.remove(&slot.key);
        self.selected.remove(&id);
        self.row_of[id as usize] = NONE;
        self.anchor = self.anchor.filter(|&anchor| anchor != id);
        self.free.push(id);
        slot
    }

    /// Frees an unlinked node and everything under it.
    fn take_branch(&mut self, id: u32) -> TreeNode<K, T> {
        let mut ids = Vec::new();
        self.collect_all(id, &mut ids);
        // Children come after their parents, so backwards each parent finds
        // its children finished.
        let mut finished: HashMap<u32, TreeNode<K, T>> = HashMap::new();
        for id in ids.into_iter().rev() {
            let slot = self.free_slot(id);
            let children = slot
                .children
                .iter()
                .map(|child| finished.remove(child).expect("children finish first"))
                .collect();
            let node = TreeNode {
                key: slot.key,
                value: slot.value,
                children: Nested(children),
                expanded: slot.expanded,
                lazy: slot.load != Load::Ready,
            };
            finished.insert(id, node);
        }
        finished.remove(&id).expect("the node itself finishes last")
    }

    /// Whether all of `ids` can go to `place`.
    pub fn check_move(&self, ids: &[u32], place: &TreePlace<K>) -> Result<(), TreeError> {
        let (parent, _) = self.resolve(place)?;
        if parent.is_some_and(|parent| ids.iter().any(|&id| self.is_within(parent, id))) {
            return Err(TreeError::IntoItself);
        }
        Ok(())
    }

    /// Whether a move would leave every node where it is.
    pub fn is_same_place(&self, ids: &[u32], place: &TreePlace<K>) -> bool {
        let Ok((parent, index)) = self.resolve(place) else {
            return false;
        };
        let mut places: Vec<usize> = Vec::with_capacity(ids.len());
        for &id in ids {
            if self.parent(id) != parent {
                return false;
            }
            places.push(self.slot(id).index as usize);
        }
        places.windows(2).all(|pair| pair[0] + 1 == pair[1])
            && places
                .first()
                .zip(places.last())
                .is_none_or(|(&first, &last)| (first..=last + 1).contains(&index))
    }

    /// Moves nodes, which keep their order, their state and their subtrees.
    pub fn move_nodes(&mut self, ids: &[u32], place: &TreePlace<K>) -> Result<(), TreeError> {
        self.check_move(ids, place)?;
        let (parent, mut index) = self.resolve(place)?;
        let moving: HashSet<u32> = ids.iter().copied().collect();
        index -= self.siblings(parent)[..index]
            .iter()
            .filter(|id| moving.contains(id))
            .count();
        // Emptying the target on the way must not close it.
        let expanded = parent.is_some_and(|parent| self.slot(parent).expanded);
        self.unlink_all(ids);
        let depth = parent.map_or(0, |parent| self.slot(parent).depth.saturating_add(1));
        for &id in ids {
            self.slot_mut(id).parent = parent.unwrap_or(NONE);
            self.set_depth(id, depth);
        }
        self.siblings_mut(parent)
            .splice(index..index, ids.iter().copied());
        self.number_siblings(parent, index);
        if let Some(parent) = parent {
            let slot = self.slot_mut(parent);
            slot.expanded = expanded && slot.is_branch();
        }
        self.rebuild_rows();
        Ok(())
    }

    fn set_depth(&mut self, id: u32, depth: u16) {
        let mut pending = vec![(id, depth)];
        while let Some((id, depth)) = pending.pop() {
            let slot = self.slot_mut(id);
            slot.depth = depth;
            pending.extend(
                slot.children
                    .iter()
                    .map(|&child| (child, depth.saturating_add(1))),
            );
        }
    }
}
