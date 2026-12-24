use super::*;
use crate::scrolling::{
    sliver_clip::{SliverClipPlacement, next_sliver_clip_key},
    sliver_layer::SliverLayerPlacement,
};
use incular_animation::{AnimationStyle, Curve};
use incular_core::Rect;
use incular_core::compact_sort::CompactSort as _;
use std::{collections::VecDeque, fmt, num::NonZeroUsize};

const DEFAULT_TREE_ROW_EXTENT: f32 = 40.0;
const DEFAULT_TREE_INDENTATION: f32 = 10.0;
const DEFAULT_TREE_ANIMATION_DURATION: Duration = Duration::from_millis(150);

/// Stable identity for a node in a `TreeSliver`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TreeSliverNodeId(pub u64);

/// A node in the owned tree model. Node IDs, rather than flattened indices,
/// are used for retained child identity and remain stable when ancestors are
/// expanded, collapsed, inserted, or removed from the model.
#[derive(Clone)]
pub struct TreeSliverNode<T> {
    id: TreeSliverNodeId,
    content: T,
    children: Vec<Self>,
    expanded: bool,
    // Depth plus one uses the nonzero niche without growing every node.
    depth: Option<NonZeroUsize>,
    parent_id: Option<TreeSliverNodeId>,
}

impl<T> TreeSliverNode<T> {
    #[must_use]
    pub fn new(content: T) -> Self {
        static NEXT_NODE_ID: IdGenerator = IdGenerator::new();
        Self {
            id: TreeSliverNodeId(NEXT_NODE_ID.next()),
            content,
            children: Vec::new(),
            expanded: false,
            depth: None,
            parent_id: None,
        }
    }

    #[must_use]
    pub fn with_children(mut self, children: impl IntoIterator<Item = Self>) -> Self {
        self.children = children.into_iter().collect();
        self
    }

    #[must_use]
    pub fn expanded(mut self, expanded: bool) -> Self {
        self.expanded = expanded && !self.children.is_empty();
        self
    }

    pub fn add_child(&mut self, child: Self) {
        self.children.push(child);
    }

    #[must_use]
    pub fn id(&self) -> TreeSliverNodeId {
        self.id
    }

    #[must_use]
    pub fn content(&self) -> &T {
        &self.content
    }

    pub fn content_mut(&mut self) -> &mut T {
        &mut self.content
    }

    #[must_use]
    pub fn children(&self) -> &[Self] {
        &self.children
    }

    pub fn children_mut(&mut self) -> &mut Vec<Self> {
        &mut self.children
    }

    #[must_use]
    pub fn is_expanded(&self) -> bool {
        self.expanded
    }

    pub fn set_expanded(&mut self, expanded: bool) {
        self.expanded = expanded && !self.children.is_empty();
    }

    /// The node's assigned depth, defaulting to zero for an unassigned node.
    #[must_use]
    pub fn depth(&self) -> usize {
        self.assigned_depth().unwrap_or(0)
    }

    /// The depth assigned by a tree model, or none before the node enters
    /// an active branch. A root's assigned depth is zero.
    #[must_use]
    pub fn assigned_depth(&self) -> Option<usize> {
        self.depth.map(|depth| depth.get() - 1)
    }

    #[must_use]
    pub fn parent_id(&self) -> Option<TreeSliverNodeId> {
        self.parent_id
    }
}

impl<T: fmt::Display> fmt::Display for TreeSliverNode<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "TreeSliverNode: {}, depth: ", self.content)?;
        match self.assigned_depth() {
            None => f.write_str("null")?,
            Some(0) => f.write_str("root")?,
            Some(depth) => write!(f, "{depth}")?,
        }
        if self.children.is_empty() {
            f.write_str(", leaf")
        } else {
            write!(f, ", parent, expanded: {}", self.expanded)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TreeRowAnimation {
    pub value: f32,
    pub expanding: bool,
}

impl TreeRowAnimation {
    #[must_use]
    pub fn collapsing(self) -> bool {
        !self.expanding
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum TreeSliverIndentation {
    None,
    #[default]
    Standard,
    Fixed(f32),
}

impl TreeSliverIndentation {
    #[must_use]
    pub fn extent(self) -> f32 {
        match self {
            Self::None => 0.0,
            Self::Standard => DEFAULT_TREE_INDENTATION,
            Self::Fixed(value) => value.max(0.0),
        }
    }
}

struct TreeAnimationState {
    controller: AnimationController,
    curve: Curve,
    expanding: bool,
    clip_key: u64,
}

#[derive(Clone, Copy)]
struct TreeActiveRow {
    id: TreeSliverNodeId,
    depth: usize,
    parent_id: Option<TreeSliverNodeId>,
}

#[derive(Clone)]
struct TreeAnimationSnapshot {
    parent_id: TreeSliverNodeId,
    parent_position: Option<usize>,
    clip_key: u64,
    value: f32,
    expanding: bool,
    direct_child_ids: Vec<TreeSliverNodeId>,
}

struct TreeState<T> {
    roots: Vec<TreeSliverNode<T>>,
    toggle_animation_style: AnimationStyle,
    active: Vec<TreeActiveRow>,
    animations: HashMap<TreeSliverNodeId, TreeAnimationState>,
    revision: u64,
    on_toggle: Option<TreeToggleCallback>,
    callback_sequence: u64,
    pending_callbacks: HashMap<TreeSliverNodeId, u64>,
}

// Complete the state change after notifying the user, even if the callback
// unwinds. Nested changes to the same branch supersede earlier completions.
struct TreeToggleCompletion<'a, T> {
    state: &'a RefCell<TreeState<T>>,
    node: TreeSliverNodeId,
    sequence: u64,
    expanded: bool,
    start: Option<Instant>,
}

impl<T> Drop for TreeToggleCompletion<'_, T> {
    fn drop(&mut self) {
        let mut state = self.state.borrow_mut();
        if state.pending_callbacks.get(&self.node) == Some(&self.sequence) {
            state.pending_callbacks.remove(&self.node);
            state.finish_toggle(self.node, self.expanded, self.start);
        }
    }
}

type TreeToggleCallback = Rc<dyn Fn(TreeSliverNodeId)>;
type TreeRowBuilder<T> =
    Rc<dyn Fn(&TreeSliverNode<T>, TreeRowAnimation, &AnimationStyle) -> Widget>;
type TreeRowExtentBuilder<T> = Rc<dyn Fn(&TreeSliverNode<T>) -> f32>;

impl<T> TreeState<T> {
    fn new(roots: Vec<TreeSliverNode<T>>) -> Self {
        let mut state = Self {
            roots,
            toggle_animation_style: AnimationStyle::new()
                .curve(Curve::Linear)
                .duration(DEFAULT_TREE_ANIMATION_DURATION),
            active: Vec::new(),
            animations: HashMap::new(),
            revision: 1,
            on_toggle: None,
            callback_sequence: 0,
            pending_callbacks: HashMap::new(),
        };
        state.rebuild_active();
        state
    }

    fn rebuild_active(&mut self) {
        self.active.clear();
        flatten_nodes(&mut self.roots, 0, None, &self.animations, &mut self.active);
    }

    fn active_ids(&self) -> Vec<TreeSliverNodeId> {
        self.active.iter().map(|row| row.id).collect()
    }

    fn find_node(&self, id: TreeSliverNodeId) -> Option<&TreeSliverNode<T>> {
        find_node_in(&self.roots, id)
    }

    fn find_node_mut(&mut self, id: TreeSliverNodeId) -> Option<&mut TreeSliverNode<T>> {
        find_node_in_mut(&mut self.roots, id)
    }

    fn flip_expansion(&mut self, id: TreeSliverNodeId) -> Option<bool> {
        let node = self.find_node_mut(id)?;
        if node.children.is_empty() {
            return None;
        }
        node.expanded = !node.expanded;
        Some(node.expanded)
    }

    fn finish_toggle(&mut self, id: TreeSliverNodeId, expanded: bool, start: Option<Instant>) {
        let current_value = self
            .animations
            .get(&id)
            .map(|animation| animation.controller.value());
        let duration = self
            .toggle_animation_style
            .duration
            .unwrap_or(DEFAULT_TREE_ANIMATION_DURATION);
        if duration.is_zero() {
            self.animations.remove(&id);
        } else {
            let curve = self
                .toggle_animation_style
                .curve
                .clone()
                .unwrap_or_default();
            let animation = self.animations.entry(id).or_insert_with(|| {
                let controller = AnimationController::new(duration);
                controller.set_value(if expanded { 0.0 } else { 1.0 });
                TreeAnimationState {
                    controller,
                    curve: Curve::Linear,
                    expanding: expanded,
                    clip_key: next_sliver_clip_key(),
                }
            });
            animation.expanding = expanded;
            animation.curve = curve;
            if let Some(value) = current_value {
                animation.controller.set_value(value);
            }
            // Unspecialized widget/controller calls start at the first
            // animation frame, not at wall-clock time inside the tap.
            match (expanded, start) {
                (true, Some(now)) => animation.controller.forward(now),
                (false, Some(now)) => animation.controller.reverse(now),
                (true, None) => animation.controller.forward_on_next_tick(),
                (false, None) => animation.controller.reverse_on_next_tick(),
            };
        }
        self.rebuild_active();
        self.revision = self.revision.checked_add(1).expect("revision exhausted");
    }

    fn tick(&mut self, now: Instant) -> bool {
        let mut changed = false;
        let mut finished = Vec::new();
        for (id, animation) in &mut self.animations {
            changed |= animation.controller.tick(now);
            if !animation.controller.is_active() {
                finished.push((*id, animation.expanding));
            }
        }
        for (id, expanding) in finished {
            self.animations.remove(&id);
            if expanding {
                if let Some(node) = self.find_node_mut(id) {
                    node.expanded = true;
                }
            } else if let Some(node) = self.find_node_mut(id) {
                node.expanded = false;
            }
            changed = true;
        }
        if changed {
            self.rebuild_active();
            self.revision = self.revision.checked_add(1).expect("revision exhausted");
        }
        changed
    }

    fn animation_snapshots(&self) -> Vec<TreeAnimationSnapshot> {
        self.animations
            .iter()
            .filter_map(|(parent_id, animation)| {
                let node = self.find_node(*parent_id)?;
                Some(TreeAnimationSnapshot {
                    parent_id: *parent_id,
                    parent_position: None,
                    clip_key: animation.clip_key,
                    value: animation
                        .curve
                        .transform(animation.controller.value().clamp(0.0, 1.0)),
                    expanding: animation.expanding,
                    direct_child_ids: node.children.iter().map(|child| child.id).collect(),
                })
            })
            .collect()
    }

    fn stage_bulk_toggles(&mut self, expanded: bool) -> Vec<TreeSliverNodeId> {
        let active = self.active.iter().map(|row| row.id).collect::<HashSet<_>>();
        let mut toggles = Vec::new();
        collect_bulk_toggles(&mut self.roots, &active, expanded, &mut toggles);
        toggles
    }
}

fn flatten_nodes<T>(
    nodes: &mut [TreeSliverNode<T>],
    depth: usize,
    parent_id: Option<TreeSliverNodeId>,
    animations: &HashMap<TreeSliverNodeId, TreeAnimationState>,
    active: &mut Vec<TreeActiveRow>,
) {
    for node in nodes {
        node.depth = depth.checked_add(1).and_then(NonZeroUsize::new);
        node.parent_id = parent_id;
        active.push(TreeActiveRow {
            id: node.id,
            depth,
            parent_id,
        });
        if (node.expanded || animations.contains_key(&node.id)) && !node.children.is_empty() {
            flatten_nodes(
                &mut node.children,
                depth + 1,
                Some(node.id),
                animations,
                active,
            );
        }
    }
}

fn find_node_in<T>(
    nodes: &[TreeSliverNode<T>],
    id: TreeSliverNodeId,
) -> Option<&TreeSliverNode<T>> {
    for node in nodes {
        if node.id == id {
            return Some(node);
        }
        if let Some(found) = find_node_in(&node.children, id) {
            return Some(found);
        }
    }
    None
}

fn find_node_in_mut<T>(
    nodes: &mut [TreeSliverNode<T>],
    id: TreeSliverNodeId,
) -> Option<&mut TreeSliverNode<T>> {
    for node in nodes {
        if node.id == id {
            return Some(node);
        }
        if let Some(found) = find_node_in_mut(&mut node.children, id) {
            return Some(found);
        }
    }
    None
}

fn find_node_id_by_content<T: PartialEq>(
    nodes: &[TreeSliverNode<T>],
    content: &T,
) -> Option<TreeSliverNodeId> {
    // Flutter scans each complete depth before descending. Queue sibling
    // slices, not individual rows, for the common wide root list.
    let mut pending = VecDeque::new();
    let mut siblings = nodes;
    loop {
        for node in siblings {
            if &node.content == content {
                return Some(node.id);
            }
            if !node.children.is_empty() {
                pending.push_back(node.children.as_slice());
            }
        }
        siblings = pending.pop_front()?;
    }
}

fn collect_bulk_toggles<T>(
    nodes: &mut [TreeSliverNode<T>],
    active: &HashSet<TreeSliverNodeId>,
    expanded: bool,
    toggles: &mut Vec<TreeSliverNodeId>,
) {
    for node in nodes {
        if node.children.is_empty() {
            continue;
        }
        collect_bulk_toggles(&mut node.children, active, expanded, toggles);
        if node.expanded != expanded {
            if active.contains(&node.id) {
                toggles.push(node.id);
            } else {
                // Fold hidden branches into the desired state before any
                // active branch fires its callback or begins to animate.
                node.expanded = expanded;
            }
        }
    }
}

struct TreeControllerCore<T> {
    state: Option<Rc<RefCell<TreeState<T>>>>,
}

/// Controller for a `TreeSliver`.
pub struct TreeSliverController<T> {
    core: Rc<RefCell<TreeControllerCore<T>>>,
}

impl<T> Clone for TreeSliverController<T> {
    fn clone(&self) -> Self {
        Self {
            core: self.core.clone(),
        }
    }
}

impl<T: 'static> TreeSliverController<T> {
    /// Finds the nearest TreeSliver controller from within a mounted row.
    #[must_use]
    pub fn maybe_of(context: &crate::BuildContext<'_>) -> Option<Self> {
        context.depend_on::<Self>()
    }

    /// Like Flutter's TreeSliverController.of, requires a containing tree.
    #[must_use]
    pub fn of(context: &crate::BuildContext<'_>) -> Self {
        Self::maybe_of(context).expect("no TreeSliverController above this context")
    }

    /// Whether this is another handle to the same controller.
    #[must_use]
    pub fn same_controller(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.core, &other.core)
    }
}

impl<T> TreeSliverController<T> {
    #[must_use]
    pub fn new() -> Self {
        Self {
            core: Rc::new(RefCell::new(TreeControllerCore { state: None })),
        }
    }

    fn attach(&self, state: Rc<RefCell<TreeState<T>>>) {
        self.core.borrow_mut().state = Some(state);
    }

    fn with_state<R>(&self, callback: impl FnOnce(&TreeState<T>) -> R) -> Option<R> {
        let state = self.core.borrow().state.clone()?;
        Some(callback(&state.borrow()))
    }

    /// Runs `callback` on the attached state, or returns `None` when the
    /// controller is unattached or the state is borrowed. The sliver keeps
    /// the state borrowed while it runs the row builder, so a mutation made
    /// from inside a builder is ignored instead of panicking.
    fn with_state_mut<R>(&self, callback: impl FnOnce(&mut TreeState<T>) -> R) -> Option<R> {
        let state = self.core.borrow().state.clone()?;
        let mut state = state.try_borrow_mut().ok()?;
        Some(callback(&mut state))
    }

    #[must_use]
    pub fn revision(&self) -> u64 {
        self.with_state(|state| state.revision).unwrap_or(0)
    }

    #[must_use]
    pub fn active_count(&self) -> usize {
        self.with_state(|state| state.active.len()).unwrap_or(0)
    }

    #[must_use]
    pub fn active_nodes(&self) -> Vec<TreeSliverNodeId> {
        self.with_state(TreeState::active_ids).unwrap_or_default()
    }

    #[must_use]
    pub fn is_active(&self, node: TreeSliverNodeId) -> bool {
        self.with_state(|state| state.active.iter().any(|row| row.id == node))
            .unwrap_or(false)
    }

    /// Inspects a node in this controller's current tree without copying
    /// its content or subtree. This also works for hidden nodes.
    pub fn with_node<R>(
        &self,
        node: TreeSliverNodeId,
        inspect: impl FnOnce(&TreeSliverNode<T>) -> R,
    ) -> Option<R> {
        self.with_state(|state| state.find_node(node).map(inspect))
            .flatten()
    }

    #[must_use]
    pub fn active_index_for(&self, node: TreeSliverNodeId) -> Option<usize> {
        self.with_state(|state| state.active.iter().position(|row| row.id == node))
            .flatten()
    }

    pub fn get_active_index_for(&self, node: TreeSliverNodeId) -> Option<usize> {
        self.active_index_for(node)
    }

    #[must_use]
    pub fn is_expanded(&self, node: TreeSliverNodeId) -> bool {
        self.with_state(|state| state.find_node(node).is_some_and(|node| node.expanded))
            .unwrap_or(false)
    }

    pub fn toggle_node(&self, node: TreeSliverNodeId) -> bool {
        self.toggle_node_starting(node, None)
    }

    pub fn toggle_node_at(&self, node: TreeSliverNodeId, now: Instant) -> bool {
        self.toggle_node_starting(node, Some(now))
    }

    fn toggle_node_starting(&self, node: TreeSliverNodeId, start: Option<Instant>) -> bool {
        let Some(owner) = self.core.borrow().state.clone() else {
            return false;
        };
        let Ok(mut state) = owner.try_borrow_mut() else {
            return false;
        };
        let Some(expanded) = state.flip_expansion(node) else {
            return false;
        };
        let Some(callback) = state.on_toggle.clone() else {
            state.pending_callbacks.remove(&node);
            state.finish_toggle(node, expanded, start);
            return true;
        };
        let sequence = state
            .callback_sequence
            .checked_add(1)
            .expect("tree toggle sequence exhausted");
        state.callback_sequence = sequence;
        state.pending_callbacks.insert(node, sequence);
        drop(state);
        let _complete = TreeToggleCompletion {
            state: &owner,
            node,
            sequence,
            expanded,
            start,
        };
        // The new expansion flag is visible now. The old row indices
        // remain queryable until the notification has returned.
        callback(node);
        true
    }

    pub fn expand_node(&self, node: TreeSliverNodeId) -> bool {
        !self.is_expanded(node) && self.toggle_node(node)
    }

    pub fn expand_node_at(&self, node: TreeSliverNodeId, now: Instant) -> bool {
        if self.is_expanded(node) {
            return false;
        }
        self.toggle_node_at(node, now)
    }

    pub fn collapse_node(&self, node: TreeSliverNodeId) -> bool {
        self.is_expanded(node) && self.toggle_node(node)
    }

    pub fn collapse_node_at(&self, node: TreeSliverNodeId, now: Instant) -> bool {
        if !self.is_expanded(node) {
            return false;
        }
        self.toggle_node_at(node, now)
    }

    pub fn expand_all(&self) {
        self.toggle_all_starting(true, None);
    }

    pub fn expand_all_at(&self, now: Instant) {
        self.toggle_all_starting(true, Some(now));
    }

    pub fn collapse_all(&self) {
        self.toggle_all_starting(false, None);
    }

    pub fn collapse_all_at(&self, now: Instant) {
        self.toggle_all_starting(false, Some(now));
    }

    fn toggle_all_starting(&self, expanded: bool, start: Option<Instant>) {
        let Some(toggles) = self.with_state_mut(|state| state.stage_bulk_toggles(expanded)) else {
            return;
        };
        // Reverse the depth-first collection order. Reuse the individual
        // toggle path so animation and callbacks have the same lifecycle.
        for id in toggles.into_iter().rev() {
            self.toggle_node_starting(id, start);
        }
    }

    pub fn tick(&self, now: Instant) -> bool {
        self.with_state_mut(|state| state.tick(now))
            .unwrap_or(false)
    }
}

impl<T> Default for TreeSliverController<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: PartialEq> TreeSliverController<T> {
    #[must_use]
    pub fn get_node_for(&self, content: &T) -> Option<TreeSliverNodeId> {
        self.with_state(|state| find_node_id_by_content(&state.roots, content))
            .flatten()
    }
}

pub struct TreeSliver<T> {
    state: Rc<RefCell<TreeState<T>>>,
    controller: TreeSliverController<T>,
    builder: TreeRowBuilder<T>,
    row_extent_builder: Option<TreeRowExtentBuilder<T>>,
    fixed_extent: f32,
    indentation: TreeSliverIndentation,
    semantic_index_offset: usize,
    add_semantic_indexes: bool,
    semantic_index_callback: Option<Rc<dyn Fn(usize) -> Option<usize>>>,
}

impl<T> Clone for TreeSliver<T> {
    fn clone(&self) -> Self {
        Self {
            state: self.state.clone(),
            controller: self.controller.clone(),
            builder: self.builder.clone(),
            row_extent_builder: self.row_extent_builder.clone(),
            fixed_extent: self.fixed_extent,
            indentation: self.indentation,
            semantic_index_offset: self.semantic_index_offset,
            add_semantic_indexes: self.add_semantic_indexes,
            semantic_index_callback: self.semantic_index_callback.clone(),
        }
    }
}

impl<T: 'static> TreeSliver<T> {
    /// Creates a tree sliver whose rows `builder` builds.
    ///
    /// The builder runs during layout. Controller mutations made from inside
    /// it (`toggle_node`, `expand_all` and so on) are ignored; schedule them
    /// from an event handler instead.
    #[must_use]
    pub fn new<W, F>(roots: Vec<TreeSliverNode<T>>, builder: F) -> Self
    where
        W: Into<Widget> + 'static,
        F: Fn(&TreeSliverNode<T>, TreeRowAnimation) -> W + 'static,
    {
        Self::from_style_builder(
            roots,
            Rc::new(move |node, animation, _| builder(node, animation).into()),
        )
    }

    fn from_style_builder(roots: Vec<TreeSliverNode<T>>, builder: TreeRowBuilder<T>) -> Self {
        let state = Rc::new(RefCell::new(TreeState::new(roots)));
        let controller = TreeSliverController::new();
        controller.attach(state.clone());
        Self {
            state,
            controller,
            builder,
            row_extent_builder: None,
            fixed_extent: DEFAULT_TREE_ROW_EXTENT,
            indentation: TreeSliverIndentation::default(),
            semantic_index_offset: 0,
            add_semantic_indexes: true,
            semantic_index_callback: None,
        }
    }

    #[must_use]
    pub fn controller(&self) -> TreeSliverController<T> {
        self.controller.clone()
    }

    #[must_use]
    pub fn with_controller(mut self, controller: TreeSliverController<T>) -> Self {
        controller.attach(self.state.clone());
        self.controller = controller;
        self
    }

    /// Replaces the row presentation without replacing the tree model.
    #[must_use]
    pub fn with_row_builder<W, F>(self, builder: F) -> Self
    where
        W: Into<Widget> + 'static,
        F: Fn(&TreeSliverNode<T>, TreeRowAnimation) -> W + 'static,
    {
        self.with_styled_row_builder(move |node, animation, _| builder(node, animation))
    }

    /// Replaces the row builder and supplies the actual toggle style to it.
    #[must_use]
    pub fn with_styled_row_builder<W, F>(mut self, builder: F) -> Self
    where
        W: Into<Widget> + 'static,
        F: Fn(&TreeSliverNode<T>, TreeRowAnimation, &AnimationStyle) -> W + 'static,
    {
        self.builder =
            Rc::new(move |node, animation, style| builder(node, animation, style).into());
        self
    }

    /// Makes a custom row or part of it toggle a branch using the nearest
    /// TreeSliver, just as the default leading disclosure icon does.
    #[must_use]
    pub fn wrap_child_to_toggle_node(node: TreeSliverNodeId, child: impl Into<Widget>) -> Widget {
        let child = child.into();
        crate::Builder::new(move |context| {
            let controller = TreeSliverController::<T>::of(context);
            crate::GestureDetector::new(child.clone())
                .on_tap(move || {
                    controller.toggle_node(node);
                })
                .into()
        })
        .into()
    }

    #[must_use]
    pub fn row_extent_builder<F>(mut self, builder: F) -> Self
    where
        F: Fn(&TreeSliverNode<T>) -> f32 + 'static,
    {
        self.row_extent_builder = Some(Rc::new(builder));
        self.fixed_extent = DEFAULT_TREE_ROW_EXTENT;
        self
    }

    #[must_use]
    pub fn row_extent(mut self, extent: f32) -> Self {
        self.row_extent_builder = None;
        self.fixed_extent = incular_core::finite_non_negative(extent);
        self
    }

    #[must_use]
    pub fn indentation(mut self, indentation: TreeSliverIndentation) -> Self {
        self.indentation = indentation;
        self
    }

    #[must_use]
    pub fn indent(self, extent: f32) -> Self {
        self.indentation(TreeSliverIndentation::Fixed(extent))
    }

    #[must_use]
    pub fn duration(self, duration: Duration) -> Self {
        self.state.borrow_mut().toggle_animation_style.duration = Some(duration);
        self
    }

    /// Controls both the branch transition and the stock disclosure rotation.
    /// Unset curve/duration fields use Flutter's linear, 150 ms defaults.
    #[must_use]
    pub fn toggle_animation_style(self, style: AnimationStyle) -> Self {
        self.state.borrow_mut().toggle_animation_style = style;
        self
    }

    #[must_use]
    pub fn on_node_toggle<F>(self, callback: F) -> Self
    where
        F: Fn(TreeSliverNodeId) + 'static,
    {
        self.state.borrow_mut().on_toggle = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn semantic_index_offset(mut self, offset: usize) -> Self {
        self.semantic_index_offset = offset;
        self
    }

    #[must_use]
    pub fn add_semantic_indexes(mut self, add: bool) -> Self {
        self.add_semantic_indexes = add;
        self
    }

    #[must_use]
    pub fn semantic_index_callback<F>(mut self, callback: F) -> Self
    where
        F: Fn(usize) -> Option<usize> + 'static,
    {
        self.semantic_index_callback = Some(Rc::new(callback));
        self
    }

    fn render(&self) -> TreeRenderSliver<T> {
        TreeRenderSliver {
            state: self.state.clone(),
            controller_scope: Rc::new(self.controller.clone()),
            builder: self.builder.clone(),
            row_extent_builder: self.row_extent_builder.clone(),
            fixed_extent: self.fixed_extent,
            indentation: self.indentation.extent(),
            semantic_index_offset: self.semantic_index_offset,
            add_semantic_indexes: self.add_semantic_indexes,
            semantic_index_callback: self.semantic_index_callback.clone(),
            active: Vec::new(),
            index: MeasuredExtentIndex::new(0, DEFAULT_TREE_ROW_EXTENT),
            extents: HashMap::new(),
            animation_distances: HashMap::new(),
            estimated_extent: self.fixed_extent.max(f32::EPSILON),
            structure_revision: 0,
        }
    }
}

impl<T: std::fmt::Display + 'static> TreeSliver<T> {
    /// Builds Flutter's standard tree rows without a custom row builder.
    /// Branches have a rotating disclosure arrow; every row reserves the
    /// same leading space and displays its node's formatted content.
    #[must_use]
    pub fn from_nodes(roots: Vec<TreeSliverNode<T>>) -> Self {
        Self::from_style_builder(
            roots,
            Rc::new(|node, _, style| {
                let mut leading = SizedBox::square(30.);
                if !node.children().is_empty() {
                    let duration = style.duration.unwrap_or(DEFAULT_TREE_ANIMATION_DURATION);
                    let symbol = crate::RichText::new(
                        crate::TextSpan::new("►").style(crate::TextStyle::new().font_size(14.)),
                    );
                    let arrow = crate::AnimatedRotation::new(
                        if node.is_expanded() { 0.25 } else { 0. },
                        duration,
                        crate::ExcludeSemantics::new(symbol),
                    )
                    .curve(style.curve.clone().unwrap_or_default());
                    leading = leading.child(crate::Center::new(Self::wrap_child_to_toggle_node(
                        node.id(),
                        arrow,
                    )));
                }
                let label = crate::Text::new(node.content().to_string());
                let row = crate::Row::new([
                    Widget::from(leading),
                    SizedBox::new().width(8.).into(),
                    label.into(),
                ])
                .cross_axis_alignment(incular_config::CrossAxisAlignment::Center);
                crate::Padding::all(8., row).into()
            }),
        )
    }
}

impl<T: 'static> Sliver for TreeSliver<T> {
    fn build(&self, controller: &ScrollController) -> Widget {
        CustomScrollView::new(vec![Box::new(self.clone()) as Box<dyn Sliver>])
            .controller(controller.clone())
            .into()
    }

    fn create_render_sliver(
        &self,
        _controller: &ScrollController,
        _axis: Axis,
        _reverse: bool,
    ) -> Box<dyn RenderSliver> {
        Box::new(self.render())
    }
}

struct TreeRenderSliver<T> {
    state: Rc<RefCell<TreeState<T>>>,
    controller_scope: Rc<TreeSliverController<T>>,
    builder: TreeRowBuilder<T>,
    row_extent_builder: Option<TreeRowExtentBuilder<T>>,
    fixed_extent: f32,
    indentation: f32,
    semantic_index_offset: usize,
    add_semantic_indexes: bool,
    semantic_index_callback: Option<Rc<dyn Fn(usize) -> Option<usize>>>,
    active: Vec<TreeActiveRow>,
    index: MeasuredExtentIndex,
    extents: HashMap<TreeSliverNodeId, f32>,
    animation_distances: HashMap<TreeSliverNodeId, f32>,
    estimated_extent: f32,
    structure_revision: u64,
}

impl<T> TreeRenderSliver<T> {
    fn sync_active(&mut self) {
        let state = self.state.borrow();
        let changed = self.active.len() != state.active.len()
            || self
                .active
                .iter()
                .zip(&state.active)
                .any(|(left, right)| left.id != right.id || left.depth != right.depth);
        if changed {
            let ids = state
                .active
                .iter()
                .map(|row| row.id)
                .collect::<HashSet<_>>();
            self.extents.retain(|id, _| ids.contains(id));
            self.animation_distances.retain(|id, _| ids.contains(id));
            self.index = MeasuredExtentIndex::new(state.active.len(), self.estimated_extent);
            for (position, row) in state.active.iter().enumerate() {
                if let Some(extent) = self.extents.get(&row.id).copied() {
                    let _ = self.index.set_measured_extent(position, extent);
                }
            }
            self.active.clear();
            self.active.extend_from_slice(&state.active);
            self.structure_revision = self
                .structure_revision
                .checked_add(1)
                .expect("structure revision exhausted");
        }
    }

    fn extent_at(&self, row: &TreeActiveRow) -> f32 {
        let Some(builder) = &self.row_extent_builder else {
            return self.fixed_extent;
        };
        self.extents.get(&row.id).copied().unwrap_or_else(|| {
            self.state
                .borrow()
                .find_node(row.id)
                .map(|node| incular_core::finite_non_negative(builder(node)))
                .unwrap_or(self.estimated_extent)
        })
    }

    fn row_animation(
        &self,
        row: &TreeActiveRow,
        animations: &[TreeAnimationSnapshot],
    ) -> TreeRowAnimation {
        row.parent_id
            .and_then(|parent| {
                animations
                    .iter()
                    .find(|animation| animation.parent_id == parent)
            })
            .map_or(
                TreeRowAnimation {
                    value: 1.0,
                    expanding: true,
                },
                |animation| TreeRowAnimation {
                    value: animation.value,
                    expanding: animation.expanding,
                },
            )
    }

    fn animation_shift(
        &self,
        position: usize,
        animations: &[TreeAnimationSnapshot],
        distances: &HashMap<TreeSliverNodeId, f32>,
    ) -> f32 {
        animations
            .iter()
            .filter_map(|animation| {
                let parent_position = animation.parent_position?;
                (parent_position < position).then_some(
                    distances.get(&animation.parent_id).copied().unwrap_or(0.0)
                        * (1.0 - animation.value),
                )
            })
            .sum()
    }
}

impl<T: 'static> RenderSliver for TreeRenderSliver<T> {
    fn perform_layout(&mut self, constraints: SliverConstraints) -> SliverLayout {
        #[cfg(debug_assertions)]
        {
            use incular_config::AxisDirection;
            let direction = constraints.axis_direction();
            debug_assert!(
                direction == AxisDirection::Down,
                "TreeSliver is only supported in Viewports with an AxisDirection.down. The current axis direction is: AxisDirection.{}.",
                match direction {
                    AxisDirection::Down => "down",
                    AxisDirection::Up => "up",
                    AxisDirection::Left => "left",
                    AxisDirection::Right => "right",
                },
            );
        }
        self.sync_active();
        if self.active.is_empty() || (self.row_extent_builder.is_none() && self.fixed_extent == 0.)
        {
            return SliverLayout {
                geometry: SliverGeometry::from_scroll_extent(constraints, 0.0),
                children: Vec::new(),
                absorbed_overlap: 0.0,
            };
        }
        let mut animations = self.state.borrow().animation_snapshots();
        for animation in &mut animations {
            animation.parent_position = self
                .active
                .iter()
                .position(|row| row.id == animation.parent_id);
        }
        let animation_ids = animations
            .iter()
            .map(|animation| animation.parent_id)
            .collect::<HashSet<_>>();
        self.animation_distances
            .retain(|id, _| animation_ids.contains(id));
        for animation in &animations {
            if !self.animation_distances.contains_key(&animation.parent_id) {
                let distance = animation
                    .direct_child_ids
                    .iter()
                    .filter_map(|id| {
                        let position = self.active.iter().position(|row| row.id == *id)?;
                        Some(self.extent_at(&self.active[position]))
                    })
                    .sum::<f32>();
                self.animation_distances
                    .insert(animation.parent_id, distance);
            }
        }
        let cache_start = (constraints.scroll_offset + constraints.cache_origin).max(0.);
        let range =
            self.index
                .flutter_child_range(cache_start, constraints.remaining_cache_extent, 0.);
        let mut positions = range.collect::<Vec<_>>();
        for animation in &animations {
            for child_id in &animation.direct_child_ids {
                if let Some(position) = self.active.iter().position(|row| row.id == *child_id) {
                    positions.push(position);
                }
            }
        }
        positions.sort_unstable();
        positions.dedup();

        let offset_of = |position| {
            self.index.offset_for_index(position)
                - self.animation_shift(position, &animations, &self.animation_distances)
        };
        // Flutter clips each run after an animating parent, through the next
        // parent (or the last retained row), to their trailing edges. The
        // leading row itself may slide to a signed position above the clip.
        let mut boundaries = animations
            .iter()
            .filter_map(|animation| {
                animation
                    .parent_position
                    .map(|position| (position, animation.clip_key))
            })
            .collect::<Vec<_>>();
        boundaries.compact_sort_by_key(|&(position, _)| position);
        let mut clips = boundaries
            .iter()
            .enumerate()
            .filter_map(|(index, &(parent, key))| {
                let end = boundaries
                    .get(index + 1)
                    .map(|&(position, _)| position)
                    .or_else(|| positions.last().copied())?;
                if end <= parent {
                    return None;
                }
                let leading = offset_of(parent) + self.extent_at(&self.active[parent]);
                let trailing = offset_of(end) + self.extent_at(&self.active[end]);
                let origin = constraints.axis.offset(leading.min(trailing), 0.);
                let size = constraints
                    .axis
                    .size((trailing - leading).abs(), constraints.cross_axis_extent);
                Some((parent + 1..=end, key, Rect::from_origin_size(origin, size)))
            })
            .peekable();

        let state = self.state.borrow();
        let mut children = Vec::with_capacity(positions.len());
        for &position in &positions {
            let row = self.active[position];
            let node = state.find_node(row.id);
            let Some(node) = node else {
                continue;
            };
            let extent = self.extent_at(&row);
            let offset = offset_of(position);
            let animation = self.row_animation(&row, &animations);
            let logical_index = position.saturating_add(self.semantic_index_offset);
            let semantic_index = if !self.add_semantic_indexes {
                None
            } else if let Some(callback) = &self.semantic_index_callback {
                callback(logical_index)
            } else {
                Some(logical_index)
            };
            let cross_offset = row.depth as f32 * self.indentation;
            let row_widget = (self.builder)(node, animation, &state.toggle_animation_style);
            let mut widget =
                Widget::shared_environment_scope(self.controller_scope.clone(), row_widget);
            while clips
                .peek()
                .is_some_and(|(range, _, _)| *range.end() < position)
            {
                let _ = clips.next();
            }
            if let Some((range, key, clip)) = clips.peek()
                && range.contains(&position)
            {
                let child_origin = constraints.axis.offset(offset, cross_offset);
                let local_clip = Rect::from_origin_size(clip.origin - child_origin, clip.size);
                widget = widget.with_sliver_layer(SliverLayerPlacement::Clip(
                    SliverClipPlacement::hard_rect(*key, local_clip),
                ));
            }
            children.push(SliverChildLayout {
                id: SliverChildId(row.id.0),
                widget,
                semantic_index,
                offset: f64::from(offset),
                cross_offset,
                constraints: box_constraints(
                    constraints.axis,
                    (constraints.cross_axis_extent - cross_offset).max(0.0),
                    extent,
                ),
                extent,
                placement: if offset
                    < constraints.scroll_offset + constraints.remaining_paint_extent
                    && offset + extent > constraints.scroll_offset
                {
                    crate::scrolling::SliverChildPlacement::Flow
                } else {
                    crate::scrolling::SliverChildPlacement::CacheOnly
                },
            });
        }
        let total_shift = animations
            .iter()
            .map(|animation| {
                self.animation_distances
                    .get(&animation.parent_id)
                    .copied()
                    .unwrap_or(0.0)
                    * (1.0 - animation.value)
            })
            .sum::<f32>();
        let scroll_extent = if self.row_extent_builder.is_none() {
            self.active.len() as f32 * self.fixed_extent
        } else {
            self.index.total_extent()
        };
        let scroll_extent = (scroll_extent - total_shift).max(0.0);
        drop(state);
        SliverLayout {
            geometry: SliverGeometry::from_scroll_extent(constraints, scroll_extent),
            children,
            absorbed_overlap: 0.0,
        }
    }

    fn child_count(&self) -> Option<usize> {
        Some(self.state.borrow().active.len())
    }

    fn scroll_layout_dependency(&self) -> crate::scrolling::SliverScrollDependency {
        crate::scrolling::SliverScrollDependency::ScrollOffset
    }

    fn set_child_extent(&mut self, child: SliverChildId, extent: f32) -> bool {
        if self.row_extent_builder.is_none() || !extent.is_finite() || extent < 0.0 {
            return false;
        }
        let id = TreeSliverNodeId(child.0);
        let Some(position) = self.active.iter().position(|row| row.id == id) else {
            return false;
        };
        self.estimated_extent = if self.extents.is_empty() {
            extent.max(f32::EPSILON)
        } else {
            self.estimated_extent
        };
        let changed = self.extents.insert(id, extent) != Some(extent);
        changed | self.index.set_measured_extent(position, extent)
    }

    fn revision(&self) -> u64 {
        self.state
            .borrow()
            .revision
            .checked_add(self.structure_revision)
            .and_then(|revision| revision.checked_add(self.index.revision()))
            .expect("tree sliver composite revision exhausted")
    }

    fn tick(&mut self, now: Instant) -> bool {
        self.state.borrow_mut().tick(now)
    }

    fn is_animating(&self) -> bool {
        !self.state.borrow().animations.is_empty()
    }
}

fn box_constraints(axis: Axis, cross_axis_extent: f32, main_extent: f32) -> Constraints {
    let cross_axis_extent = cross_axis_extent.max(0.0);
    let main_extent = main_extent.max(0.0);
    match axis {
        Axis::Vertical => Constraints::new(0.0, cross_axis_extent, main_extent, main_extent),
        Axis::Horizontal => Constraints::new(main_extent, main_extent, 0.0, cross_axis_extent),
    }
}
