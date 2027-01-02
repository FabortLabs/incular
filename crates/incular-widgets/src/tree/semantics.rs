//! Semantic-tree construction and semantic action classification.
//!
//! The pass is incremental. Invalidation marks render objects with
//! [`SemanticsDirty`] and marks the path to them, and the pass enters only
//! marked subtrees: a clean subtree keeps its retained semantic nodes and
//! only lends its top-level nodes to the parent's child list. A retained
//! node that merely lies on the path to a marked one is not written at all,
//! and its child list stays as it is, so a node that changes among many
//! siblings costs the path to it, not the siblings. A frame with nothing
//! marked does no semantic work at all.

use super::*;
use incular_semantics::{
    AccessibilityFocusBlockType, AttributedString, CheckedState, CustomSemanticsAction,
    CustomSemanticsActionId, SemanticAction, SemanticAnnotationFlag, SemanticAnnotationFlags,
    SemanticValidationResult, SemanticsHitTestBehavior, SemanticsInputType, StringAttribute,
};
use std::{borrow::Cow, collections::hash_map::Entry, rc::Rc};

pub(super) mod absorb;
pub(super) mod child_configurations;
mod graft;
pub(super) mod paragraph;
pub(super) mod table;
mod text_runs;
mod traversal;
mod viewport;
use absorb::AbsorbScratch;
use traversal::TraversalItem;

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct SemanticCollectionContext {
    item_index: Option<usize>,
    set_size: Option<usize>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum SemanticTextMerge {
    #[default]
    None,
    CompatibleLabels,
    CompatibleChoices,
    NestedLabelAndHint,
    CompatibleControls,
    CompatibleNativeHeader,
    CompatibleActions,
    GestureLabel {
        gesture: ElementId,
        label: ElementId,
    },
    HintAndValue {
        take_value: bool,
        merge_labels: bool,
    },
}

#[derive(Default)]
struct MergedSemanticFields {
    hint: String,
    hint_attributes: Vec<StringAttribute>,
    value: Option<String>,
    value_attributes: Vec<StringAttribute>,
    direction: Option<TextDirection>,
}

/// Whether a point query wants a node. The element is `None` for a synthetic
/// node, such as a span of a paragraph.
type AcceptSemanticNode<'a> = dyn Fn(&SemanticNode, Option<ElementId>) -> bool + 'a;

#[derive(Default)]
struct MergedNestedHints {
    text: String,
    attributes: Vec<StringAttribute>,
    direction: Option<TextDirection>,
}

#[derive(Default)]
struct MergedSemanticSummary {
    label: String,
    label_attributes: Vec<StringAttribute>,
    routed_value: Option<Box<AttributedString>>,
    slider_values: Option<Box<MergedSliderValues>>,
    text_editor: MergedTextEditor,
    direction: Option<TextDirection>,
    heading: Option<u8>,
    validation: SemanticValidationResult,
    annotation_flags: SemanticAnnotationFlags,
    input_type: SemanticsInputType,
    controls_nodes: Option<Arc<[String]>>,
    focus_block: AccessibilityFocusBlockType,
    custom_actions: Vec<CustomSemanticsActionId>,
    has_custom_callback: bool,
    standard_actions: u32,
    enabled: Option<bool>,
    checked: Option<CheckedState>,
    selected: Option<bool>,
    expanded: Option<bool>,
    toggled: Option<bool>,
    required: Option<bool>,
    focusable: bool,
    focused: bool,
    keyboard_focus_action: bool,
    /// A merged text field takes focus without advertising the action.
    implicit_focus: bool,
    hit_test: SemanticsHitTestBehavior,
    tags: Vec<incular_semantics::SemanticsTag>,
}

#[derive(Default)]
enum MergedTextEditor {
    #[default]
    Absent,
    Single(ElementId),
    Ambiguous,
}

impl MergedTextEditor {
    fn add(&mut self, editor: ElementId) {
        *self = match self {
            Self::Absent => Self::Single(editor),
            Self::Single(_) | Self::Ambiguous => Self::Ambiguous,
        };
    }

    fn unique(&self) -> Option<ElementId> {
        match *self {
            Self::Single(editor) => Some(editor),
            _ => None,
        }
    }
}

#[derive(Default)]
struct MergedSliderValues {
    increased: Option<AttributedString>,
    decreased: Option<AttributedString>,
}

const MERGED_SLIDER_ACTIONS: [SemanticActionKind; 2] =
    [SemanticActionKind::Increment, SemanticActionKind::Decrement];

// Stable bit positions for explicitly supplied, argumentless widget callbacks.
const MERGEABLE_SEMANTIC_ACTIONS: [SemanticActionKind; 11] = [
    SemanticActionKind::Activate,
    SemanticActionKind::LongPress,
    SemanticActionKind::Dismiss,
    SemanticActionKind::Increment,
    SemanticActionKind::Decrement,
    SemanticActionKind::ScrollForward,
    SemanticActionKind::ScrollBackward,
    SemanticActionKind::ScrollLeft,
    SemanticActionKind::ScrollRight,
    SemanticActionKind::ScrollUp,
    SemanticActionKind::ScrollDown,
];

// Explicit MergeSemantics may borrow these application-supplied handlers.
// This neither broadens automatic action-fragment merging nor promotes a
// text editor's implicit clipboard capabilities.
const MERGED_BOUND_ACTIONS: [SemanticActionKind; 16] = [
    SemanticActionKind::Focus,
    SemanticActionKind::ShowOnScreen,
    SemanticActionKind::Expand,
    SemanticActionKind::Collapse,
    SemanticActionKind::Copy,
    SemanticActionKind::Cut,
    SemanticActionKind::Paste,
    SemanticActionKind::SetText,
    SemanticActionKind::SetSelection,
    SemanticActionKind::MoveCursorForwardByCharacter,
    SemanticActionKind::MoveCursorBackwardByCharacter,
    SemanticActionKind::MoveCursorForwardByWord,
    SemanticActionKind::MoveCursorBackwardByWord,
    SemanticActionKind::ScrollToOffset,
    SemanticActionKind::DidGainAccessibilityFocus,
    SemanticActionKind::DidLoseAccessibilityFocus,
];
const _: () =
    assert!(MERGEABLE_SEMANTIC_ACTIONS.len() + MERGED_BOUND_ACTIONS.len() <= u32::BITS as usize);

fn merged_standard_actions(mask: u32) -> impl Iterator<Item = SemanticActionKind> {
    MERGEABLE_SEMANTIC_ACTIONS
        .into_iter()
        .chain(MERGED_BOUND_ACTIONS)
        .enumerate()
        .filter_map(move |(bit, kind)| (mask & (1 << bit) != 0).then_some(kind))
}

fn mergeable_callback_mask(callbacks: &SemanticCallbacks) -> u16 {
    MERGEABLE_SEMANTIC_ACTIONS
        .into_iter()
        .enumerate()
        .fold(0, |mask, (bit, action)| {
            mask | if callbacks.supports(action) {
                1 << bit
            } else {
                0
            }
        })
}

impl MergedSemanticSummary {
    fn add_choice_state(&mut self, state: &SemanticState) {
        self.checked = merge_checked_state(self.checked, state.checked);
        self.selected = merge_tristate(self.selected, selected_state(state));
        self.expanded = merge_tristate(self.expanded, state.expanded);
        self.toggled = merge_tristate(self.toggled, state.toggled);
        self.required = merge_tristate(self.required, state.required_state());
    }

    fn add_label(
        &mut self,
        label: &str,
        direction: Option<TextDirection>,
        attributes: &[StringAttribute],
    ) {
        append_semantic_text(
            &mut self.label,
            &mut self.label_attributes,
            &mut self.direction,
            label,
            direction,
            attributes,
        );
    }

    fn add_tags(&mut self, tags: &[incular_semantics::SemanticsTag]) {
        for tag in tags {
            if !self.tags.contains(tag) {
                self.tags.push(tag.clone());
            }
        }
    }

    fn add_custom_actions(&mut self, callbacks: &SemanticCallbacks) {
        for binding in &callbacks.custom {
            self.custom_actions.push(binding.action.get_identifier());
            self.has_custom_callback |= binding.callback.is_some();
        }
    }
}

/// Paint and cache bounds of the owning sliver viewport, in world space.
fn append_semantic_text(
    output: &mut String,
    output_attributes: &mut Vec<StringAttribute>,
    output_direction: &mut Option<TextDirection>,
    text: &str,
    direction: Option<TextDirection>,
    attributes: &[StringAttribute],
) {
    if output_direction.is_none() {
        *output_direction = direction;
    }
    if text.is_empty() {
        return;
    }
    if !output.is_empty() {
        output.push('\n');
    }
    let embedded = direction.filter(|direction| Some(*direction) != *output_direction);
    if let Some(direction) = embedded {
        output.push(match direction {
            TextDirection::Ltr => '\u{202a}',
            TextDirection::Rtl => '\u{202b}',
        });
    }
    if !attributes.is_empty() {
        let offset = output.encode_utf16().count();
        output_attributes.extend(attributes.iter().map(|attribute| {
            let range = attribute.range();
            attribute.with_range((offset + range.start)..(offset + range.end))
        }));
    }
    output.push_str(text);
    if embedded.is_some() {
        output.push('\u{202c}');
    }
}

#[derive(Clone, Copy)]
struct SemanticSliverWindow {
    visible: Option<Rect>,
    cache: Rect,
}

struct ChildTagScope {
    tag: incular_semantics::SemanticsTag,
    outer: Option<Rc<Self>>,
}

impl ChildTagScope {
    fn extend(
        outer: Option<Rc<Self>>,
        tag: Option<&incular_semantics::SemanticsTag>,
    ) -> Option<Rc<Self>> {
        match tag {
            Some(tag) => Some(Rc::new(Self {
                tag: tag.clone(),
                outer,
            })),
            None => outer,
        }
    }

    fn for_children(
        outer: Option<Rc<Self>>,
        entry: &Element,
        emitted_node: bool,
    ) -> Option<Rc<Self>> {
        let viewport_tag = matches!(entry.widget.kind(), WidgetKind::SliverViewport { .. })
            .then(crate::Viewport::use_two_pane_semantics_tag);
        let outer = Self::extend(outer, viewport_tag);
        let outer = Self::extend(
            outer,
            (!emitted_node && entry.widget.semantic_properties().sliver_scroll_excluded)
                .then(crate::Viewport::exclude_from_scrolling_tag),
        );
        Self::extend(
            outer,
            entry.widget.semantic_properties().tag_for_children.as_ref(),
        )
    }

    /// Appends every scope's tag the node lacks, outermost first. A node
    /// that already carries them all, as a re-collected one does, keeps its
    /// slice untouched.
    fn apply(&self, state: &mut SemanticState) {
        let missing = std::iter::successors(Some(self), |scope| scope.outer.as_deref())
            .filter(|scope| !state.tags.contains(&scope.tag))
            .count();
        if missing == 0 {
            return;
        }
        let mut tags = Vec::with_capacity(state.tags.len() + missing);
        tags.extend(std::mem::take(&mut state.tags));
        self.append_outermost_first(&mut tags);
        state.tags = tags.into_boxed_slice();
    }

    fn append_outermost_first(&self, tags: &mut Vec<incular_semantics::SemanticsTag>) {
        if let Some(outer) = &self.outer {
            outer.append_outermost_first(tags);
        }
        if !tags.contains(&self.tag) {
            tags.push(self.tag.clone());
        }
    }
}

/// The elements waiting to be visited by the semantics pass, last first.
#[derive(Default)]
pub(super) struct SemanticVisits {
    /// Each element with the index of its context.
    pending: Vec<(ElementId, u32)>,
    contexts: Vec<VisitContext>,
}

impl SemanticVisits {
    fn clear(&mut self) {
        self.pending.clear();
        self.contexts.clear();
    }

    fn push(&mut self, element: ElementId, context: VisitContext) {
        self.pending.push((element, self.contexts.len() as u32));
        self.contexts.push(context);
    }

    /// Queues children that share `context`, in reverse of `children`.
    fn push_all(&mut self, children: impl Iterator<Item = ElementId>, context: VisitContext) {
        let queued = self.pending.len();
        let index = self.contexts.len() as u32;
        self.pending.extend(children.map(|child| (child, index)));
        if self.pending.len() != queued {
            self.contexts.push(context);
        }
    }

    /// Takes the last queued element. Contexts above its own belonged to
    /// elements that were queued after it and are done.
    fn pop(&mut self) -> Option<(ElementId, &VisitContext)> {
        let (element, context) = self.pending.pop()?;
        self.contexts.truncate(context as usize + 1);
        Some((element, &self.contexts[context as usize]))
    }
}

/// What an element's walk passes on to the elements it queues. Siblings
/// share one, so queueing a child copies only its id.
#[derive(Clone)]
struct VisitContext {
    /// Index in `builds` of the nearest collected semantic ancestor, or
    /// `TOP_LEVEL`.
    parent: u32,
    collection: Option<SemanticCollectionContext>,
    /// Most recent locale annotation on the traversal path.
    locale_scope: Option<ElementId>,
    inherited_tags: Option<Rc<ChildTagScope>>,
    /// Collect the full content of every element below, whatever its marks
    /// say.
    force_content: bool,
    /// Every bound below may have moved, although content is unchanged.
    force_bounds: bool,
    /// The visual ancestor set an accessibility subtree block.
    subtree_focus_blocked: bool,
    /// Compatible text fragments may join an established semantic node.
    parent_text_merge: SemanticTextMerge,
    /// Plain text belongs to an enclosing Focus annotation until a
    /// descendant independent semantics boundary starts its own group.
    merges_focus_labels: bool,
    /// The parent's world transform followed by its child content
    /// transform; this element's own offset is not applied yet.
    parent_world: CoreTransform,
    /// Inherited perspective requires the retained paint matrix instead
    /// of the ordinary affine bounds path.
    needs_projection: bool,
    /// Visibility clip inherited from ancestor slivers. Measured bounds
    /// and actions remain intact for cached, hidden semantic nodes.
    viewport_clip: Option<Rect>,
    /// Approximate accessibility geometry from ordinary paint clips
    /// and sliver clippers. Unlike the scrolling viewport's visibility
    /// clip, it constrains the projected node's actual bounds.
    semantic_bounds_clip: Option<Rect>,
    /// Window to apply to the immediate children of a sliver viewport.
    sliver_window: Option<SemanticSliverWindow>,
}

/// How an element passes its walk on to its children. The rest of their
/// [`VisitContext`] is the same whether or not the element has a node.
struct ChildVisits {
    parent: u32,
    collection: Option<SemanticCollectionContext>,
    inherited_tags: Option<Rc<ChildTagScope>>,
    force_content: bool,
    force_bounds: bool,
    /// Enter only the children on the path to a mark.
    only_marked: bool,
}

/// What the pass collected for one element. `F` is where the full build is:
/// [`Builds`] keeps its position, lends it and hands it out.
#[derive(Clone, Copy)]
pub(super) enum Collected<F> {
    /// A complete node: every property was rebuilt.
    Full(F),
    /// A retained node whose properties are unchanged; only its bounds and
    /// child list are rewritten.
    Bounds {
        element: ElementId,
        bounds: Rect,
        reveal_bounds: Option<Rect>,
        hidden: Option<bool>,
        /// See [`SemanticBuild::order_stands`].
        order_stands: bool,
    },
}

impl<F> Collected<F> {
    fn map<G>(self, full: impl FnOnce(F) -> G) -> Collected<G> {
        match self {
            Self::Full(build) => Collected::Full(full(build)),
            Self::Bounds {
                element,
                bounds,
                reveal_bounds,
                hidden,
                order_stands,
            } => Collected::Bounds {
                element,
                bounds,
                reveal_bounds,
                hidden,
                order_stands,
            },
        }
    }
}

impl<F: std::borrow::Borrow<SemanticBuild>> Collected<F> {
    fn reveal_bounds(&self) -> Option<Rect> {
        match self {
            Self::Full(build) => build.borrow().reveal_bounds,
            Self::Bounds { reveal_bounds, .. } => *reveal_bounds,
        }
    }

    fn element(&self) -> ElementId {
        match self {
            Self::Full(build) => build.borrow().element,
            Self::Bounds { element, .. } => *element,
        }
    }

    fn order_stands(&self) -> bool {
        match self {
            Self::Full(build) => build.borrow().order_stands,
            Self::Bounds { order_stands, .. } => *order_stands,
        }
    }
}

/// The nodes a pass collected, in visit order. A scroll moves many nodes and
/// rebuilds few, and a full build is many times the size of a move, so the
/// full builds are apart from the list that has an entry for every node.
#[derive(Default)]
pub(super) struct Builds {
    /// A full build by its position in `full`.
    nodes: Vec<Collected<u32>>,
    /// Emptied one by one as builds are taken.
    full: Vec<Option<SemanticBuild>>,
}

impl Builds {
    fn len(&self) -> usize {
        self.nodes.len()
    }

    fn clear(&mut self) {
        self.nodes.clear();
        self.full.clear();
    }

    fn push_full(&mut self, build: SemanticBuild) {
        let at = u32::try_from(self.full.len()).expect("a pass collects under 2^32 nodes");
        self.full.push(Some(build));
        self.nodes.push(Collected::Full(at));
    }

    fn lend(&self, node: Collected<u32>) -> Collected<&SemanticBuild> {
        node.map(|at| {
            self.full[at as usize]
                .as_ref()
                .expect("a taken build is not read again")
        })
    }

    fn get(&self, index: usize) -> Option<Collected<&SemanticBuild>> {
        self.nodes.get(index).map(|&node| self.lend(node))
    }

    fn iter(&self) -> impl Iterator<Item = Collected<&SemanticBuild>> {
        self.nodes.iter().map(|&node| self.lend(node))
    }

    /// The full builds that were not taken.
    fn iter_full(&self) -> impl Iterator<Item = &SemanticBuild> {
        self.full.iter().flatten()
    }

    fn is_full(&self, index: usize) -> bool {
        matches!(self.nodes.get(index), Some(Collected::Full(_)))
    }

    fn full(&self, index: usize) -> Option<&SemanticBuild> {
        match *self.nodes.get(index)? {
            Collected::Full(at) => self.full[at as usize].as_ref(),
            Collected::Bounds { .. } => None,
        }
    }

    fn full_mut(&mut self, index: usize) -> Option<&mut SemanticBuild> {
        match *self.nodes.get(index)? {
            Collected::Full(at) => self.full[at as usize].as_mut(),
            Collected::Bounds { .. } => None,
        }
    }

    /// Moves the build out. Nothing may read a full one here afterwards.
    fn take(&mut self, index: usize) -> Collected<SemanticBuild> {
        match self.nodes[index] {
            Collected::Full(at) => Collected::Full(
                self.full[at as usize]
                    .take()
                    .expect("a build is taken once"),
            ),
            moved @ Collected::Bounds { .. } => moved.map(|_| unreachable!("it only moved")),
        }
    }

    /// Moves a full build into the tree's new node, for which only the child
    /// list is left to write.
    fn take_inserted(&mut self, index: usize) -> SemanticBuild {
        let Collected::Full(build) = self.take(index) else {
            unreachable!("only a retained node keeps its properties");
        };
        self.nodes[index] = Collected::Bounds {
            element: build.element,
            bounds: build.bounds,
            reveal_bounds: build.reveal_bounds,
            hidden: None,
            order_stands: build.order_stands,
        };
        build
    }

    /// Keeps the nodes for whose index `keep` holds.
    fn retain(&mut self, mut keep: impl FnMut(usize) -> bool) {
        let mut index = 0;
        self.nodes.retain(|_| {
            index += 1;
            keep(index - 1)
        });
    }
}

#[cfg(debug_assertions)]
fn check_expandable_semantics(build: &SemanticBuild) -> Option<TreeError> {
    let expanded = build.state.expanded?;
    let expand = build.actions.contains(&SemanticActionKind::Expand);
    let collapse = build.actions.contains(&SemanticActionKind::Collapse);
    let reason = match (expanded, expand, collapse) {
        (_, true, true) => {
            "An expandable node cannot have both expand and collapse actions set at the same time."
        }
        (true, true, false) => "An expanded node cannot have an expand action.",
        (false, false, true) => "A collapsed node cannot have a collapse action.",
        _ => return None,
    };
    Some(TreeError::InvalidExpandableSemantics {
        element: build.element,
        reason,
    })
}

/// Parent index of a top-level semantic node.
const TOP_LEVEL: u32 = u32::MAX;

/// Parent index below a retained node whose child list is not collected
/// this pass: nothing under it records an edge, and its clean children are
/// not visited.
const RETAINED_LIST: u32 = u32::MAX - 1;

#[derive(Default)]
struct SyntheticSemanticChanges {
    pub(super) kept: Vec<SemanticNodeId>,
    pub(super) dropped: Vec<SemanticNodeId>,
    pub(super) detached: Vec<SemanticNodeId>,
}

impl SyntheticSemanticChanges {
    pub(super) fn clear(&mut self) {
        self.kept.clear();
        self.dropped.clear();
        self.detached.clear();
    }
}

/// How a node's child list is made from the children collected for it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ChildAssembly {
    /// Exactly the collected children.
    Collected,
    Grid,
    Table,
    Viewport,
    TextFragments,
}

/// Every semantic node with a parent edge (or top-level slot) this pass. Only
/// a changed child list asks, so they are sorted for the first lookup.
#[derive(Default)]
struct AttachedNodes {
    ids: Vec<SemanticNodeId>,
    sorted: bool,
}

impl AttachedNodes {
    fn reset(&mut self, ids: &[SemanticNodeId]) {
        self.ids.clear();
        self.ids.extend_from_slice(ids);
        self.sorted = false;
    }

    fn contains(&mut self, id: SemanticNodeId) -> bool {
        if !self.sorted {
            self.ids.sort_unstable();
            self.sorted = true;
        }
        contains_sorted(&self.ids, id)
    }
}

/// Buffers the semantics pass reuses, so a pass that collects a few nodes
/// allocates only for those nodes.
#[derive(Default)]
pub(super) struct SemanticsScratch {
    visits: SemanticVisits,
    builds: Builds,
    /// Child ids of the node being written.
    child_ids: Vec<SemanticNodeId>,
    /// Child edges in visit order: (parent build index, sequence, child).
    edges: Vec<(u32, u32, ElementId)>,
    traversal_items: Vec<TraversalItem>,
    /// Elements still to search inside a clean subtree.
    retained: Vec<ElementId>,
    /// The semantic node of each build.
    build_ids: Vec<SemanticNodeId>,
    /// The semantic node of each edge's child.
    edge_ids: Vec<SemanticNodeId>,
    attached: AttachedNodes,
    absorb: AbsorbScratch,
    /// Synthetic nodes created by tables and rich paragraph ranges.
    synthetic_changes: SyntheticSemanticChanges,
    /// Pane-relevant state changes from the current collection pass.
    changed_viewport_children: FastHashMap<SemanticNodeId, viewport::PaneChild>,
    /// Nodes dropped from a re-collected child list.
    detached: Vec<SemanticNodeId>,
    /// Scroll nodes re-collected after a scroll offset change.
    scrolls: Vec<ElementId>,
    traversal_links_last_pass: bool,
    /// The sort inputs besides geometry that the last pass ordered by.
    order_inputs_epoch: u64,
    /// The top-level node list was not collected this pass and stands, the
    /// way a retained node's child list does under `RETAINED_LIST`.
    top_level_retained: bool,
    named_traversal_detached: Vec<SemanticNodeId>,
    invalid_traversal_parent: Option<(ElementId, ElementId)>,
    /// The reading order of large sibling groups, reused while nothing
    /// it was computed from changed.
    sibling_orders: FastHashMap<ElementId, SiblingOrder>,
    /// One sibling group while it is reordered.
    reordered: Vec<(u32, u32, ElementId)>,
    /// Nodes the last pass collected, and how many of them whole.
    collected: (usize, usize),
}

impl SemanticsScratch {
    /// Capacity the buffers with an entry for each collected node, and the one
    /// of whole nodes, keep whatever a pass collects.
    const KEPT: usize = 256;
    const KEPT_FULL: usize = 64;

    /// Shrinks the buffers once a pass has collected `collected` nodes, the
    /// second number of them whole. Mounting or enabling semantics collects
    /// the whole tree once; the passes after it collect what changed. Keep a
    /// size only when the pass before needed it as well.
    fn release_excess(&mut self, collected: (usize, usize)) {
        fn release<T>(buffer: &mut Vec<T>, keep: usize) {
            if buffer.capacity() > keep * 2 {
                buffer.shrink_to(keep);
            }
        }
        let before = std::mem::replace(&mut self.collected, collected);
        let keep = Self::KEPT.max(collected.0.min(before.0) * 2);
        release(&mut self.builds.nodes, keep);
        release(&mut self.visits.pending, keep);
        release(&mut self.edges, keep);
        release(&mut self.build_ids, keep);
        release(&mut self.edge_ids, keep);
        release(&mut self.attached.ids, keep);
        let keep = Self::KEPT_FULL.max(collected.1.min(before.1) * 2);
        release(&mut self.builds.full, keep);
    }
}

/// Groups with fewer siblings are sorted every pass.
const SIBLING_ORDER_CACHE_MIN: usize = 16;
/// Parents whose order is kept at once; the cache restarts when full.
const SIBLING_ORDER_CACHE_CAPACITY: usize = 64;

/// A sibling group's reading order as last computed. Reading order
/// depends on the children, their placement relative to the parent, their
/// sort keys and route barriers, the parent's order policy and its
/// reading direction. Placement and the order inputs are covered by tree
/// counters that any change to them bumps.
#[derive(Default)]
struct SiblingOrder {
    /// The children in visit order.
    children: Vec<ElementId>,
    direction: Option<TextDirection>,
    geometry_epoch: u64,
    inputs_epoch: u64,
    /// For each reading position, the child's index in visit order.
    order: Vec<u32>,
    /// Where each child is, in visit order, or nothing when that depends on
    /// more than the content the children are in. A viewport's list gains and
    /// loses rows as it scrolls while the rows it keeps stay where they are.
    places: Vec<TraversalItem>,
}

impl WidgetTree {
    fn effective_semantics_demand(&self) -> bool {
        self.semantics_enabled || self.has_semantics_debugger()
    }

    pub(super) fn painter_semantics_demand_before_change(&self) -> Option<bool> {
        self.painter_semantics_demand
            .get()
            .map(|_| self.effective_semantics_demand())
    }

    pub(super) fn notify_painter_semantics_demand_change(&self, previous: Option<bool>) {
        let Some(previous) = previous else {
            return;
        };
        let needed = self.effective_semantics_demand();
        if needed == previous {
            return;
        }
        let demand = self
            .painter_semantics_demand
            .get()
            .expect("demand was already observed");
        demand
            .owner_epoch
            .set(demand.owner_epoch.get().wrapping_add(1));
        demand.changed.notify();
    }

    pub(super) fn painter_semantics_revision(&self) -> u64 {
        self.painter_semantics_demand
            .get()
            .map_or(0, |demand| demand.owner_epoch.get())
    }

    pub(super) fn observe_painter_semantics_demand(&self) -> Option<u64> {
        let demand = self.painter_semantics_demand.get_or_init(Default::default);
        demand.changed.track();
        self.effective_semantics_demand()
            .then(|| demand.owner_epoch.get())
    }

    /// Enables or disables the semantics pass. Trees start enabled; a native
    /// host disables it while no assistive technology is listening, so
    /// ordinary frames skip collection and the retained semantic graph is
    /// released. A mounted `SemanticsDebugger` keeps collection running.
    /// After enabling, lay out before collecting size-dependent painter regions.
    pub fn set_semantics_enabled(&mut self, enabled: bool) {
        let previous_demand = self.painter_semantics_demand_before_change();
        self.semantics_enabled = enabled;
        self.notify_painter_semantics_demand_change(previous_demand);
        if !enabled {
            #[cfg(debug_assertions)]
            self.semantic_role_issues.clear();
            // Removing nodes one by one keeps the revision monotonic, so a
            // re-enabled projection never mistakes a rebuilt graph for an
            // unchanged one.
            self.semantic_parking_candidates.clear();
            for (_, node) in self.parked_mounted_semantic_ids.drain() {
                let _ = self.semantics.remove(node);
            }
            for (_, node) in self.semantic_ids.drain() {
                let _ = self.semantics.remove(node);
            }
            for (_, pane) in self.viewport_semantic_panes.drain() {
                let _ = self.semantics.remove(pane);
            }
            for (_, wrappers) in self.table_semantic_wrappers.drain() {
                for id in wrappers.into_ids() {
                    let _ = self.semantics.remove(id);
                }
            }
            for (_, parts) in self.paragraph_semantic_nodes.drain() {
                for id in parts {
                    let _ = self.semantics.remove(id);
                }
            }
            self.semantics.set_root(None);
            self.paragraph_semantic_targets.clear();
            self.semantic_reveal_bounds.clear();
            self.semantic_point_order.clear();
            self.feedback_targets.refresh(|_| [None; 2]);
            self.semantics_scratch.sibling_orders = FastHashMap::default();
            // Nothing is marked while the graph is released (see
            // `mark_render_semantics`), so the next pass collects everything.
            self.semantics_full_pass = true;
        }
    }

    #[must_use]
    pub const fn semantics_enabled(&self) -> bool {
        self.semantics_enabled
    }

    /// Marks only the mounted render object's semantics and its ancestor path
    /// for collection. A retired handle must not dirty another render object.
    #[doc(hidden)]
    pub fn mark_needs_semantics_update(&mut self, render: RenderObjectId) -> bool {
        if !self.semantics_enabled || !self.renders.contains(render.0) {
            return false;
        }
        self.mark_render_semantics(render, SemanticsDirty::Node);
        true
    }

    /// Whether the editor configuration permits offering semantic Paste
    /// once the focused window's clipboard is available.
    #[doc(hidden)]
    pub fn text_field_allows_semantic_paste(&self, element: ElementId) -> bool {
        self.elements.get(element.0).is_some_and(|entry| {
            matches!(entry.widget.kind(), WidgetKind::TextField(spec)
                if spec.enabled && !spec.read_only && spec.keyboard_selection_enabled
                    && editor_semantic_clipboard_options(spec).is_some_and(|options| options.paste))
        })
    }

    /// Changes only the affected editor nodes when the clipboard status
    /// changes, without a full semantics rebuild or paint invalidation.
    #[doc(hidden)]
    pub fn set_semantic_pasteable_editor(&mut self, editor: Option<ElementId>) {
        if self.semantic_pasteable_editor == editor {
            return;
        }
        let previous = std::mem::replace(&mut self.semantic_pasteable_editor, editor);
        for element in [previous, editor].into_iter().flatten() {
            if let Some(render) = self.render_id(element) {
                self.mark_render_semantics(render, SemanticsDirty::Node);
            }
        }
    }

    /// Invalidates the retained semantic boundary when the host view
    /// becomes available or is disposed, without marking layout or paint.
    #[doc(hidden)]
    pub fn mark_platform_view_semantics(&mut self, id: incular_platform::PlatformViewId) {
        if !self.semantics_enabled {
            return;
        }
        let render = self.tracked.platform_views.iter().find_map(|element| {
            let entry = self.elements.get(element.0)?;
            let marker = crate::platform_view::platform_view_marker(entry.widget.kind())?;
            (marker.presentation && marker.controller.id() == id).then_some(entry.render)
        });
        if let Some(render) = render {
            self.mark_render_semantics(render, SemanticsDirty::Node);
        }
    }

    fn geometry_stamp(&self) -> (u64, u64, u64) {
        (
            self.diagnostics.layouts,
            self.diagnostics.compositor_only_updates,
            self.diagnostics.scroll_offset_updates,
        )
    }

    /// Publishes leader transforms before hover, focus, or semantics use
    /// the current frame's follower geometry. Share the pre-paint pass.
    #[doc(hidden)]
    pub fn refresh_follower_links_for_geometry(&mut self) {
        if self.tracked.followers.is_empty() {
            return;
        }
        let stamp = self.geometry_stamp();
        if self.follower_link_geometry_stamp != Some(stamp) {
            self.compositor.publish_leader_links();
            self.follower_link_geometry_stamp = Some(stamp);
        }
    }

    pub fn update_semantics(&mut self) {
        let _ = self.try_update_semantics();
    }

    /// Whether an active semantic graph has newly deferred work.
    #[doc(hidden)]
    #[must_use]
    pub fn has_pending_semantics_update(&self) -> bool {
        (self.semantics_enabled || !self.tracked.semantics_debuggers.is_empty())
            && (self.semantics_full_pass
                || self
                    .root
                    .and_then(|root| self.render_id(root))
                    .and_then(|render| self.renders.get(render.0))
                    .is_some_and(|root| root.subtree_needs_semantics))
    }

    /// Collects semantics and reports invalid node configuration or
    /// traversal grafts. Malformed nodes are not sent to the host.
    pub fn try_update_semantics(&mut self) -> Result<(), TreeError> {
        if !self.semantics_enabled && self.tracked.semantics_debuggers.is_empty() {
            return Ok(());
        }
        self.flush_sliver_reclips();
        self.flush_focus_semantics_changes();
        let stamp = self.geometry_stamp();
        // External focus changes and scroll-only geometry bypass ordinary
        // semantic dirty bits. Preserve a previous traversal error on retry.
        if self.root.is_some()
            && stamp == self.semantics_geometry_stamp
            && !self.has_pending_semantics_update()
        {
            return self.semantic_traversal_result();
        }
        self.update_frame_semantics(stamp)
    }

    fn update_frame_semantics(&mut self, stamp: (u64, u64, u64)) -> Result<(), TreeError> {
        let _span = tracing::info_span!("incular.semantics").entered();
        if stamp.2 != self.semantics_geometry_stamp.2 {
            // Scrolling moves the compositor only, so a scroll node's offset
            // value and edge actions would go stale. Re-collect the scroll
            // nodes that have one (their own content only). The viewport
            // index keeps this independent of unrelated semantic subtrees.
            let mut scrolls = std::mem::take(&mut self.semantics_scratch.scrolls);
            scrolls.clear();
            scrolls.extend(
                self.tracked
                    .scroll_views
                    .iter()
                    .copied()
                    .filter(|id| self.semantic_ids.contains_key(id)),
            );
            for &id in &scrolls {
                if let Some(render) = self.elements.get(id.0).map(|entry| entry.render) {
                    self.mark_render_semantics(render, SemanticsDirty::Node);
                }
            }
            scrolls.clear();
            self.semantics_scratch.scrolls = scrolls;
        }
        if stamp != self.semantics_geometry_stamp {
            self.semantics_geometry_stamp = stamp;
            if !self.tracked.followers.is_empty() {
                // Follower visibility gates on compositor leader
                // publication, which otherwise happens only inside paint.
                // Publish first so collection reflects this frame's layout
                // instead of the previous paint; the gate itself is
                // unchanged, so genuinely hidden content stays out.
                self.refresh_follower_links_for_geometry();
                let followers = std::mem::take(&mut self.tracked.followers);
                for &follower in &followers {
                    if let Some(render) = self.elements.get(follower.0).map(|entry| entry.render) {
                        self.mark_render_semantics(render, SemanticsDirty::Subtree);
                    }
                }
                self.tracked.followers = followers;
            }
        }
        let root = self
            .root
            .and_then(|root| self.elements.get(root.0).map(|entry| (root, entry.render)));
        let full = std::mem::take(&mut self.semantics_full_pass);
        let Some((root, root_render)) = root else {
            #[cfg(debug_assertions)]
            self.semantic_role_issues.clear();
            self.semantics.set_root(None);
            self.semantic_point_order.clear();
            return Ok(());
        };
        if !full
            && !self
                .render_live(root_render, "semantic root render must remain live")
                .subtree_needs_semantics
        {
            return self.semantic_traversal_result();
        }
        let refresh_child_routes = (!self.tracked.child_semantics_delegates.is_empty() && full)
            || self.child_configuration_routes_need_refresh();
        if refresh_child_routes {
            match self.prepare_child_configuration_routes() {
                Ok(routes) => self.child_configuration_routes = routes,
                Err(error) => {
                    // Do not publish a partially processed arrangement.
                    self.semantics_full_pass = true;
                    return Err(error);
                }
            }
        }
        let assemble_child_owners =
            refresh_child_routes || self.child_configuration_scope_needs_assembly();
        self.refresh_semantics_block_reach();
        let _phase_guard = self.guard_phase_root(FramePhase::Semantics);
        #[cfg(feature = "devtools")]
        let trace = self.devtools_trace_begin_element(root, TracePhase::Semantics);
        let mut scratch = std::mem::take(&mut self.semantics_scratch);
        let has_traversal_links = !self.tracked.semantic_traversal_links.is_empty()
            || !self.measured_overlay_slots.is_empty();
        // Opted-in cross-branch names can affect a physically unrelated
        // subtree. Ordinary semantic updates retain their incremental path.
        let full = full
            || has_traversal_links
            || scratch.traversal_links_last_pass
            || assemble_child_owners;
        self.collect_semantics(root, full, &mut scratch);
        if !self.absorb_compatible_semantics(&mut scratch, full) {
            self.collect_semantics(root, true, &mut scratch);
            self.absorb_compatible_semantics(&mut scratch, true);
        }
        // Marks made from here on describe changes after this pass.
        self.semantics_pass = self.semantics_pass.wrapping_add(1);
        #[cfg(debug_assertions)]
        let inexpandable = scratch
            .builds
            .iter_full()
            .find_map(check_expandable_semantics);
        #[cfg(debug_assertions)]
        if let Some(error) = inexpandable {
            // Collection consumed the dirty bits. Retry from a clean full
            // pass without replacing the previous valid publication.
            self.semantics_full_pass = true;
            self.semantics_scratch = scratch;
            #[cfg(feature = "devtools")]
            self.devtools_trace_end(trace);
            return Err(error);
        }
        self.child_configuration_routes
            .promote_siblings(&scratch.builds, &mut scratch.edges);
        let hit_orders = self.graft_semantic_traversal(
            &mut scratch.builds,
            &mut scratch.edges,
            &mut scratch.named_traversal_detached,
            &mut scratch.invalid_traversal_parent,
        );
        let collected = (scratch.builds.len(), scratch.builds.full.len());
        self.apply_semantics(&mut scratch);
        scratch.release_excess(collected);
        self.apply_grafted_hit_orders(hit_orders);
        self.feedback_targets
            .refresh(|element| self.feedback_semantic_nodes(element));
        scratch.traversal_links_last_pass = has_traversal_links;
        #[cfg(debug_assertions)]
        {
            self.semantic_role_issues = self.semantics.role_issues_with_action_blocks(|node| {
                self.element_for_semantic_node(node)
                    .is_some_and(|element| self.pointer_actions_blocked(element))
            });
        }
        self.semantics_scratch = scratch;
        #[cfg(feature = "devtools")]
        self.devtools_trace_end(trace);
        self.semantic_traversal_result()
    }

    fn semantic_traversal_result(&self) -> Result<(), TreeError> {
        self.semantics_scratch
            .invalid_traversal_parent
            .map_or(Ok(()), |(parent, child)| {
                Err(TreeError::InvalidSemanticTraversalParent { parent, child })
            })
    }

    /// Walks the marked part of the tree from `root`, collecting a node for
    /// every entered element that has semantics and an edge for every
    /// semantic node (collected or retained) under its semantic parent.
    fn collect_semantics(&mut self, root: ElementId, full: bool, scratch: &mut SemanticsScratch) {
        if full {
            // Marks may have been skipped while nothing collected.
            self.semantic_geometry_epoch += 1;
        }
        let SemanticsScratch {
            visits,
            builds,
            edges,
            retained,
            top_level_retained,
            ..
        } = scratch;
        visits.clear();
        builds.clear();
        edges.clear();
        // A parked anchor drops out of the scroll branch's semantics, but
        // its popup is still visible and belongs to the overlay, not to
        // the offstage row. Keep explicit exclusion boundaries intact.
        for entry in self
            .detached_overlay_roots()
            .into_iter()
            .filter(|entry| entry.parked)
            .rev()
        {
            let mut ancestor = Some(entry.stack);
            let mut excluded = false;
            while let Some(id) = ancestor {
                let Some(widget) = self.elements.get(id.0) else {
                    break;
                };
                if semantics_hidden(self, widget) {
                    excluded = true;
                    break;
                }
                ancestor = widget.parent;
            }
            if !excluded {
                visits.push(
                    entry.popup,
                    VisitContext {
                        parent: TOP_LEVEL,
                        collection: None,
                        locale_scope: None,
                        inherited_tags: None,
                        force_content: true,
                        force_bounds: true,
                        subtree_focus_blocked: false,
                        parent_text_merge: SemanticTextMerge::None,
                        merges_focus_labels: false,
                        parent_world: entry.parent_world,
                        needs_projection: false,
                        viewport_clip: None,
                        semantic_bounds_clip: None,
                        sliver_window: None,
                    },
                );
            }
        }
        // Layout-only ancestors give the graph no root node, so the top-level
        // list is a child list too. When no node below the root can have
        // appeared or disappeared, keep it and enter only the marked
        // branches; otherwise every clean top-level subtree would be
        // revisited to lend its nodes again.
        let root_dirty = self
            .render_live(
                self.element_live(root, "semantic root element must remain live")
                    .render,
                "semantic root render must remain live",
            )
            .semantics_dirty;
        *top_level_retained = !full && visits.pending.is_empty() && !root_dirty.any_content();
        visits.push(
            root,
            VisitContext {
                parent: if *top_level_retained {
                    RETAINED_LIST
                } else {
                    TOP_LEVEL
                },
                collection: None,
                locale_scope: None,
                inherited_tags: None,
                force_content: full,
                force_bounds: full,
                subtree_focus_blocked: false,
                parent_text_merge: SemanticTextMerge::None,
                merges_focus_labels: false,
                parent_world: CoreTransform::IDENTITY,
                needs_projection: false,
                viewport_clip: None,
                semantic_bounds_clip: None,
                sliver_window: None,
            },
        );
        // Set when a node below a retained child list turns out to have
        // appeared or disappeared. Marks never announce that (see
        // `SemanticsDirty::is_content_scope`), so it is only a guard: the
        // graph is then collected whole instead of being left inconsistent.
        let mut inconsistent = false;
        while let Some((element, visit)) = visits.pop() {
            self.diagnostics.semantics_visits += 1;
            let entry = self.element_live(element, "semantic traversal element must remain live");
            if !visit.force_content
                && !visit.force_bounds
                && !self
                    .render_live(entry.render, "semantic render must remain live")
                    .subtree_needs_semantics
            {
                if visit.parent != RETAINED_LIST {
                    self.retained_semantic_edges(element, visit.parent, edges, retained);
                }
                continue;
            }
            let render = entry.render;
            // Only changed content below asks who shares it, so a pass over
            // moved elements never does.
            let shares_content = !visit.force_content
                && self
                    .render_live(render, "semantic render must remain live")
                    .semantics_dirty
                    .has_descendant_content()
                && (self.absorbed_semantics.absorbs(element)
                    || self.shares_descendant_content(element, entry, visit.subtree_focus_blocked));
            let merges_inline = entry.widget.semantic_properties().merge_inline_paragraph;
            let node = self.render_live_mut(render, "semantic render must remain live");
            let dirty = node.semantics_dirty;
            node.semantics_dirty = SemanticsDirty::Clean;
            node.subtree_needs_semantics = false;
            let scope = VisitScope {
                // A node whose own content is stale, or below which a node
                // may have appeared or disappeared, rebuilds fully.
                content: visit.force_content
                    || dirty.any_content()
                    || merges_inline && (dirty.own_bounds() || dirty.has_descendant_bounds()),
                subtree_content: visit.force_content || dirty.subtree_content() || shares_content,
                own_bounds: visit.force_bounds || dirty.own_bounds(),
                bounds_below: visit.force_bounds || dirty.bounds_below(),
                descendant_bounds: dirty.has_descendant_bounds(),
                moved: dirty.bounds_below(),
                clean_below: !dirty.has_descendant_bounds() && !dirty.has_descendant_content(),
            };
            self.collect_semantics_inner(element, scope, builds, edges, visits, &mut inconsistent);
        }
        if inconsistent && !full {
            debug_assert!(
                false,
                "a semantic node changed presence without a subtree mark"
            );
            self.collect_semantics(root, true, scratch);
        }
    }

    /// Whether changed content below `entry` can change what its clean
    /// descendants publish: a value that became conflicting, for example, no
    /// longer merges into the node that took the others.
    fn shares_descendant_content(
        &self,
        element: ElementId,
        entry: &Element,
        subtree_focus_blocked: bool,
    ) -> bool {
        matches!(entry.widget.kind(), WidgetKind::IndexedSemantics { .. })
            || entry.widget.semantic_properties().merge_inline_paragraph
            || !entry.children.is_empty() && is_simple_semantic_text(entry)
            || can_own_hint_value(entry, effective_focus_block(entry, subtree_focus_blocked))
            || can_own_control_relations(entry)
            || self.sliver_label_annotation_candidate(element, entry)
            || can_own_validation_labels(entry)
            || can_own_button_labels(entry)
    }

    /// Lends the top-level semantic nodes of a clean subtree to `parent`.
    /// Its marks are clear, so the nodes it emitted last pass are current
    /// and they are exactly the elements with a semantic id.
    fn retained_semantic_edges(
        &self,
        element: ElementId,
        parent: u32,
        edges: &mut Vec<(u32, u32, ElementId)>,
        stack: &mut Vec<ElementId>,
    ) {
        stack.clear();
        stack.push(element);
        while let Some(element) = stack.pop() {
            if self.semantic_ids.contains_key(&element) {
                edges.push((parent, edges.len() as u32, element));
                continue;
            }
            let Some(entry) = self.elements.get(element.0) else {
                continue;
            };
            if self.semantics_hidden(entry) {
                continue;
            }
            stack.extend(self.semantic_children(element, entry).iter().rev());
        }
    }

    fn refresh_semantics_block_reach(&mut self) {
        if self.tracked.sibling_blockers.is_empty() && self.semantics_block_reach.is_empty() {
            return;
        }
        let mut next = FastHashSet::default();
        for &blocker in &self.tracked.sibling_blockers {
            let mut current = blocker;
            while let Some(entry) = self.elements.get(current.0) {
                if !self.can_contribute_merged_semantics(entry) || !next.insert(current) {
                    break;
                }
                let Some(parent) = entry.parent else {
                    break;
                };
                let Some(parent_entry) = self.elements.get(parent.0) else {
                    break;
                };
                let props = parent_entry.widget.semantic_properties();
                // The block still applies to siblings immediately inside
                // this container. It must not suppress siblings outside it.
                if props
                    .explicit
                    .as_ref()
                    .is_some_and(|explicit| explicit.state.container)
                    || absorbs_descendant_semantics(parent_entry)
                    || self.semantics_hidden(parent_entry)
                    || self.fitted_children_have_no_semantic_geometry(parent_entry)
                    || matches!(
                        parent_entry.widget.kind(),
                        WidgetKind::Button(_) | WidgetKind::Table { .. }
                    )
                    || matches!(parent_entry.widget.kind(), WidgetKind::IndexedStack { index, .. }
                        if index.and_then(|slot| parent_entry.children.get(slot)) != Some(&current))
                {
                    break;
                }
                current = parent;
            }
        }
        let previous = std::mem::replace(&mut self.semantics_block_reach, next);
        let changed_parents = previous
            .symmetric_difference(&self.semantics_block_reach)
            .filter_map(|child| self.elements.get(child.0)?.parent)
            .filter_map(|parent| self.elements.get(parent.0).map(|entry| entry.render))
            .collect::<FastHashSet<_>>();
        for parent in changed_parents {
            // For example, a visibility change nested in an ordinary padding
            // can change the accessible child list of its outer parent.
            self.mark_render_semantics(parent, SemanticsDirty::Subtree);
        }
    }

    /// The children whose semantics `entry` exposes: none for a node that
    /// merges its subtree, the selected child of an indexed stack, and the
    /// children from the last one that blocks its previous siblings.
    fn semantic_children<'a>(
        &self,
        element: ElementId,
        entry: &'a Element,
    ) -> Cow<'a, [ElementId]> {
        if absorbs_descendant_semantics(entry) {
            return Cow::Borrowed(&[]);
        }
        self.visible_semantic_children(element, entry)
    }

    fn visible_semantic_children<'a>(
        &self,
        element: ElementId,
        entry: &'a Element,
    ) -> Cow<'a, [ElementId]> {
        if matches!(entry.widget.kind(), WidgetKind::Button(_))
            || self.fitted_children_have_no_semantic_geometry(entry)
        {
            return Cow::Borrowed(&[]);
        }
        if let WidgetKind::IndexedStack { index, .. } = entry.widget.kind() {
            return Cow::Borrowed(
                index
                    .and_then(|slot| entry.children.get(slot))
                    .map(std::slice::from_ref)
                    .unwrap_or_default(),
            );
        }
        if let Some(grouped) = self.sliver_semantics_children(element, entry) {
            return Cow::Owned(grouped);
        }
        if let Some(visible) = self
            .render_live(entry.render, "semantic render remains live")
            .inline_visible_children()
        {
            let mut filtered: Vec<_> = entry
                .children
                .iter()
                .copied()
                .filter(|child| {
                    self.elements
                        .get(child.0)
                        .is_some_and(|entry| visible.contains(&entry.render))
                })
                .collect();
            let start = filtered
                .iter()
                .rposition(|child| self.semantics_block_reach.contains(child))
                .unwrap_or(0);
            filtered.drain(..start);
            return Cow::Owned(filtered);
        }
        if self.semantics_block_reach.is_empty() {
            return Cow::Borrowed(&entry.children);
        }
        let first_visible_child = entry
            .children
            .iter()
            .rposition(|child| self.semantics_block_reach.contains(child))
            .unwrap_or(0);
        Cow::Borrowed(&entry.children[first_visible_child..])
    }

    /// Whether `entry` is a viewport whose `SliverSemantics` anchors adopt
    /// some of its children. A grouped child is marked through the viewport,
    /// not its anchor, so every child is collected again when it is entered.
    fn regroups_sliver_semantics(&self, entry: &Element) -> bool {
        matches!(entry.widget.kind(), WidgetKind::SliverViewport { .. })
            && entry
                .sliver_child_ids()
                .iter()
                .any(|id| crate::scrolling::is_semantics_anchor(*id))
    }

    /// The children a `SliverSemantics` grouping changes: an anchor's are
    /// the other children of its sliver, and its viewport's are the children
    /// left in no group. `None` where no anchor applies.
    fn sliver_semantics_children(
        &self,
        element: ElementId,
        entry: &Element,
    ) -> Option<Vec<ElementId>> {
        let anchors = |viewport: &Element| -> Vec<SliverChildId> {
            viewport
                .sliver_child_ids()
                .iter()
                .copied()
                .filter(|id| crate::scrolling::is_semantics_anchor(*id))
                .collect()
        };
        if matches!(entry.widget.kind(), WidgetKind::SliverViewport { .. }) {
            let anchors = anchors(entry);
            if anchors.is_empty() {
                return None;
            }
            let ids = entry.sliver_child_ids();
            return Some(
                entry
                    .children
                    .iter()
                    .enumerate()
                    .filter(|(slot, _)| {
                        ids.get(*slot).is_none_or(|id| {
                            !anchors
                                .iter()
                                .any(|anchor| crate::scrolling::in_semantics_group(*anchor, *id))
                        })
                    })
                    .map(|(_, child)| *child)
                    .collect(),
            );
        }
        let parent = self.elements.get(entry.parent?.0)?;
        if !matches!(parent.widget.kind(), WidgetKind::SliverViewport { .. }) {
            return None;
        }
        let ids = parent.sliver_child_ids();
        let slot = parent.children.iter().position(|child| *child == element)?;
        let anchor = *ids.get(slot)?;
        if !crate::scrolling::is_semantics_anchor(anchor) {
            return None;
        }
        // A nested anchor's children belong to it, not to this one.
        let nested = anchors(parent);
        Some(
            entry
                .children
                .iter()
                .copied()
                .chain(
                    parent
                        .children
                        .iter()
                        .zip(ids)
                        .filter(|(_, id)| {
                            crate::scrolling::in_semantics_group(anchor, **id)
                                && !nested.iter().any(|inner| {
                                    *inner != anchor
                                        && crate::scrolling::in_semantics_group(anchor, *inner)
                                        && crate::scrolling::in_semantics_group(*inner, **id)
                                })
                        })
                        .map(|(child, _)| *child),
                )
                .collect(),
        )
    }

    /// Writes the collected nodes and edges into the retained graph:
    /// allocates IDs for new nodes, rebuilds the child list of every
    /// collected node, and removes nodes no longer attached anywhere.
    fn apply_semantics(&mut self, scratch: &mut SemanticsScratch) {
        let SemanticsScratch {
            builds,
            child_ids,
            edges,
            traversal_items,
            build_ids,
            edge_ids,
            attached,
            synthetic_changes,
            changed_viewport_children,
            detached,
            named_traversal_detached,
            absorb,
            top_level_retained,
            sibling_orders,
            reordered,
            order_inputs_epoch,
            ..
        } = scratch;
        // Allocate stable IDs for every new node before wiring any edges, so
        // a parent's child list can name children collected after it. Native
        // accessibility must receive a coherent tree on the same frame a
        // transient opens, not one semantic pass later.
        // A viewport parent is assembled before changed descendants.
        // Snapshot their pane-relevant metadata from this frame's builds.
        let exclude_tag = crate::Viewport::exclude_from_scrolling_tag();
        changed_viewport_children.clear();
        build_ids.clear();
        #[cfg(feature = "devtools")]
        let mut inserted = HashSet::new();
        for index in 0..builds.len() {
            let build = builds.get(index).expect("a collected node");
            let element = build.element();
            if let Some(&id) = self.semantic_ids.get(&element)
                && let Some(old) = self.semantics.node(id)
            {
                build_ids.push(id);
                let before = viewport::PaneChild::from_state(&old.state, exclude_tag);
                let now = match build {
                    Collected::Full(build) => {
                        viewport::PaneChild::from_state(&build.state, exclude_tag)
                    }
                    Collected::Bounds {
                        hidden: Some(hidden),
                        ..
                    } => viewport::PaneChild {
                        visible_index: if hidden { None } else { old.state.item_index },
                        ..before
                    },
                    _ => before,
                };
                if now != before {
                    changed_viewport_children.insert(id, now);
                }
                continue;
            }
            let Collected::Full(build) = build else {
                unreachable!("only a retained node keeps its properties");
            };
            // The panes of a scrollable divide its content between two nodes
            // below. Any other new node lacks only its children then.
            let has_panes = matches!(
                self.element_live(element, "semantic element remains live")
                    .widget
                    .kind(),
                WidgetKind::Scroll { .. }
                    | WidgetKind::SliverViewport { .. }
                    | WidgetKind::TwoDimensionalScrollView { .. }
            );
            let build = if has_panes {
                build.clone()
            } else {
                builds.take_inserted(index)
            };
            let node = SemanticNode {
                id: SemanticNodeId(ArenaId::from_parts(0, 0)),
                role: build.role,
                label: build.label,
                value: build.value,
                description: build.description,
                bounds: build.bounds,
                state: build.state,
                actions: build.actions,
                children: Vec::new(),
            };
            let id = if let Some(id) = self.parked_mounted_semantic_ids.remove(&element) {
                assert!(self.semantics.restore_parked(id, node));
                id
            } else {
                self.semantics.insert(node)
            };
            self.semantic_ids.insert(element, id);
            build_ids.push(id);
            #[cfg(feature = "devtools")]
            inserted.insert(element);
        }
        // Edges were recorded in visit order, so sorting by parent keeps
        // each child list in logical order. Top-level edges sort last.
        sort_edges(edges);
        let same_order_inputs =
            std::mem::replace(order_inputs_epoch, self.tracked.semantic_order_epoch)
                == self.tracked.semantic_order_epoch;
        self.sort_sibling_groups(
            edges,
            builds,
            same_order_inputs,
            traversal_items,
            sibling_orders,
            reordered,
        );
        edge_ids.clear();
        edge_ids.extend(edges.iter().map(|(_, _, child)| {
            *self
                .semantic_ids
                .get(child)
                .expect("semantic id allocated before edges are wired")
        }));
        attached.reset(edge_ids);
        synthetic_changes.clear();
        detached.clear();
        detached.append(named_traversal_detached);
        detached.append(&mut absorb.gone);
        let mut cursor = 0;
        // Collection builds fresh values each pass, so moving them into the
        // retained graph avoids a second copy of every label and action list.
        for (index, &id) in build_ids.iter().enumerate() {
            let build = builds.take(index);
            let element = build.element();
            self.diagnostics.semantics_nodes_assembled += 1;
            if let Some(bounds) = build.reveal_bounds() {
                self.semantic_reveal_bounds.insert(element, bounds);
            } else if !self.semantic_reveal_bounds.is_empty() {
                self.semantic_reveal_bounds.remove(&element);
            }
            let start = cursor;
            while cursor < edges.len() && edges[cursor].0 == index as u32 {
                cursor += 1;
            }
            child_ids.clear();
            child_ids.extend_from_slice(&edge_ids[start..cursor]);
            // Every child of an unchanged list is attached again; most
            // re-collected parents keep their list.
            if let Some(old) = self.semantics.node(id)
                && old.children != **child_ids
            {
                let pane = self.viewport_semantic_panes.get(&element);
                detached.extend(
                    old.children
                        .iter()
                        .filter(|child| Some(*child) != pane && !attached.contains(**child)),
                );
            }
            let children = match self
                .element_live(element, "semantic element remains live")
                .widget
                .kind()
            {
                WidgetKind::TwoDimensionalScrollView { .. } => ChildAssembly::Grid,
                WidgetKind::Table { .. } => ChildAssembly::Table,
                WidgetKind::SliverViewport { .. } | WidgetKind::Scroll { .. } => {
                    ChildAssembly::Viewport
                }
                WidgetKind::Text { .. } => ChildAssembly::TextFragments,
                WidgetKind::TextField(spec)
                    if spec.literal_spans.is_some()
                        || self.paragraph_semantic_nodes.contains_key(&element) =>
                {
                    ChildAssembly::TextFragments
                }
                _ => ChildAssembly::Collected,
            };
            if children == ChildAssembly::Grid {
                self.assemble_grid_semantic_pane(element, id, &build, child_ids, detached);
            }
            if children == ChildAssembly::Table {
                let is_table = match &build {
                    Collected::Full(build) => build.role == SemanticRole::Table,
                    Collected::Bounds { .. } => self
                        .semantics
                        .node(id)
                        .is_some_and(|node| node.role == SemanticRole::Table),
                };
                if is_table {
                    self.assemble_semantic_table(
                        element,
                        &edges[start..cursor],
                        child_ids,
                        synthetic_changes,
                    );
                } else {
                    // An explicit role can replace the widget's table role.
                    // Its previous synthetic nodes leave via the same
                    // detached child sweep as all other old nodes.
                    self.table_semantic_wrappers.remove(&element);
                }
            }

            if children == ChildAssembly::TextFragments {
                self.assemble_paragraph_semantics(
                    element,
                    id,
                    &edges[start..cursor],
                    child_ids,
                    synthetic_changes,
                );
            }

            #[cfg(feature = "devtools")]
            let semantic_revision_before = self.semantics.revision();
            if children == ChildAssembly::Viewport {
                self.assemble_viewport_semantic_panes(
                    element,
                    id,
                    build,
                    (child_ids, &edges[start..cursor]),
                    changed_viewport_children,
                    detached,
                );
            } else {
                match build {
                    Collected::Full(build) => {
                        let _ = self.semantics.update(
                            id,
                            SemanticNode {
                                id,
                                role: build.role,
                                label: build.label,
                                value: build.value,
                                description: build.description,
                                bounds: build.bounds,
                                state: build.state,
                                actions: build.actions,
                                children: child_ids.clone(),
                            },
                        );
                    }
                    Collected::Bounds { bounds, hidden, .. } => {
                        let _ = self
                            .semantics
                            .update_geometry_and_visibility(id, bounds, child_ids, hidden);
                    }
                }
            }
            self.remember_semantic_point_order(Some(id), &edges[start..cursor]);
            if let Some(pane) = self.viewport_semantic_panes.get(&element).copied() {
                self.remember_viewport_pane_point_order(element, pane, &edges[start..cursor]);
            }
            #[cfg(feature = "devtools")]
            if (inserted.contains(&element)
                || self.semantics.revision() != semantic_revision_before)
                && let Some(element) = self.elements.get_mut(element.0)
            {
                element.dev.semantic_updates = element.dev.semantic_updates.saturating_add(1);
            }
        }
        // Synthetic table wrappers and paragraph ranges have no element edges.
        // Keep the IDs they reused out of the detached-subtree sweep.
        if !synthetic_changes.dropped.is_empty() {
            synthetic_changes.dropped.sort_unstable();
            attached
                .ids
                .retain(|id| !contains_sorted(&synthetic_changes.dropped, *id));
            detached.append(&mut synthetic_changes.dropped);
        }
        if !synthetic_changes.kept.is_empty() {
            attached.ids.append(&mut synthetic_changes.kept);
            attached.sorted = false;
        }
        detached.append(&mut synthetic_changes.detached);
        builds.clear();
        let top_level = &edges[cursor..];
        let top_level_ids = &edge_ids[cursor..];
        if *top_level_retained {
            debug_assert!(
                top_level.is_empty(),
                "a retained top level records no edges"
            );
        } else {
            // Every top-level node is a root: layout-only ancestors create no
            // semantic node, so the graph is a forest whenever one has several
            // semantic children. Publishing only the first would leave the rest
            // unreachable from the native window.
            if *top_level_ids != *self.semantics.roots() {
                detached.extend(
                    self.semantics
                        .roots()
                        .iter()
                        .filter(|root| !attached.contains(**root)),
                );
                self.semantics.set_roots(top_level_ids.iter().copied());
            }
            self.remember_semantic_point_order(None, top_level);
        }
        // A detached node takes its semantic subtree with it, except for any
        // node this pass attached somewhere else. A still-mounted candidate
        // can reserve its identity without retaining any exported actions.
        let mut removed_any = false;
        while let Some(id) = detached.pop() {
            if attached.contains(id) {
                continue;
            }
            let node = if let Some(&element) = self.semantic_parking_candidates.get(&id) {
                let parked = self.semantics.park(id);
                if parked.is_some() {
                    self.parked_mounted_semantic_ids.insert(element, id);
                }
                parked
            } else {
                self.semantics.remove(id)
            };
            if let Some(node) = node {
                self.semantic_point_order.remove(&Some(id));
                self.paragraph_semantic_targets.remove(&id);
                removed_any = true;
                detached.extend(node.children);
            }
        }
        self.semantic_parking_candidates.clear();
        if removed_any {
            let semantics = &self.semantics;
            self.semantic_ids
                .retain(|_, node| semantics.node(*node).is_some());
            self.semantic_reveal_bounds
                .retain(|element, _| self.semantic_ids.contains_key(element));
            self.table_semantic_wrappers
                .retain(|element, _| self.semantic_ids.contains_key(element));
            self.paragraph_semantic_nodes
                .retain(|element, _| self.semantic_ids.contains_key(element));
            self.viewport_semantic_panes.retain(|element, pane| {
                self.semantic_ids.contains_key(element) && semantics.node(*pane).is_some()
            });
        }
    }

    /// An index applies to one semantic item, not to each of its independent
    /// child nodes. A single semantic boundary can carry the index itself;
    /// several explicit boundaries need a common owner. Stop at each explicit
    /// boundary, so its descendants do not count as additional sibling items.
    fn indexed_item_has_independent_children(&self, element: ElementId, entry: &Element) -> bool {
        fn visit(tree: &WidgetTree, element: ElementId, count: &mut u8) -> bool {
            let Some(entry) = tree.elements.get(element.0) else {
                return false;
            };
            if !tree.can_contribute_merged_semantics(entry) {
                return false;
            }
            if entry
                .widget
                .semantic_properties()
                .explicit
                .as_ref()
                .is_some_and(|node| node.state.container || node.state.explicit_child_nodes)
            {
                *count += 1;
                return *count == 2;
            }
            tree.semantic_children(element, entry)
                .iter()
                .copied()
                .any(|child| visit(tree, child, count))
        }

        let mut count = 0;
        self.semantic_children(element, entry)
            .iter()
            .copied()
            .any(|child| visit(self, child, &mut count))
    }

    /// An index is a semantic annotation even when the row has nothing
    /// to say. Recognize paint-only boxes through their simple wrappers
    /// without walking arbitrary builders, controls or merged content.
    fn indexed_paint_only_item<'a>(&'a self, mut entry: &'a Element) -> bool {
        loop {
            let widget = &entry.widget;
            let properties = widget.semantic_properties();
            if properties.explicit.is_some()
                || properties.label.is_some()
                || properties.merge_descendants
                || widget.excludes_semantics_subtree()
                || !properties.callbacks.is_none()
            {
                return false;
            }
            match widget.kind() {
                WidgetKind::Box { .. } => return entry.children.is_empty(),
                WidgetKind::Constrained { .. }
                | WidgetKind::Colored { .. }
                | WidgetKind::Decorated { .. }
                    if entry.children.is_empty() =>
                {
                    return true;
                }
                WidgetKind::Constrained { .. }
                | WidgetKind::Colored { .. }
                | WidgetKind::Decorated { .. }
                | WidgetKind::RepaintBoundary { .. }
                | WidgetKind::IndexedSemantics { .. } => {
                    let [child] = entry.children.as_slice() else {
                        return false;
                    };
                    let Some(next) = self.elements.get(child.0) else {
                        return false;
                    };
                    entry = next;
                }
                _ => return false,
            }
        }
    }

    /// Collects the semantic node, if any, of `element`, which was just taken
    /// from `work`, and queues its semantic children in reverse so they pop in
    /// logical order.
    fn collect_semantics_inner(
        &self,
        element: ElementId,
        scope: VisitScope,
        out: &mut Builds,
        edges: &mut Vec<(u32, u32, ElementId)>,
        work: &mut SemanticVisits,
        inconsistent: &mut bool,
    ) {
        let context = work.contexts.last().expect("the visit has a context");
        let inherited_tags = context.inherited_tags.clone();
        let VisitContext {
            parent: semantic_parent,
            collection,
            locale_scope,
            parent_world,
            needs_projection,
            subtree_focus_blocked,
            parent_text_merge,
            merges_focus_labels,
            mut viewport_clip,
            mut semantic_bounds_clip,
            mut sliver_window,
            ..
        } = *context;
        let _node_guard = self.guard_element(FramePhase::Semantics, element);
        let entry = self.element_live(element, "semantic traversal element must remain live");
        if self.semantics_hidden(entry) {
            return;
        }
        let render_id = entry.render;
        let render = self.render_live(render_id, "semantic render must remain live");
        // A shown popup paints in the overlay, not inside its portal's
        // scroll viewport, so it leaves every inherited viewport clip, as
        // Flutter attaches an overlay child's semantics to the Overlay.
        if !self.tracked.transient_portals.is_empty()
            && self.transient_popup_marker(render_id).is_some()
        {
            viewport_clip = None;
            semantic_bounds_clip = None;
            sliver_window = None;
        }
        // The world transform accumulates down the walk, so bounds cost no
        // walk over the ancestors per node.
        let parent_world = if self.view_space_overlay_roots.contains(&render_id) {
            self.rendered_overlay_spaces
                .get(&render_id)
                .map_or(CoreTransform::IDENTITY, |space| space.paint_to_view)
        } else {
            parent_world
        };
        let world = parent_world.then(self.render_placement(render_id, render));
        if matches!(
            entry.widget.kind(),
            WidgetKind::CompositedTransformFollower { .. }
        ) && (!world.has_drawable_area() || !self.follower_content_visible(render_id))
        {
            // Unlinked followers can show their fallback only in a
            // drawable ancestor space. Collapsed paint cannot expose it.
            return;
        }
        let child_world = world.then(self.child_content_transform(render_id));
        let needs_projection =
            needs_projection && !self.view_space_overlay_roots.contains(&render_id);
        let projected_children = needs_projection
            || render.wheel_state().is_some()
            || matches!(
                render.object.kind(),
                RenderKind::Transform {
                    projection: Some(_),
                    ..
                }
            );
        let project_clip = |rect| {
            if needs_projection {
                let matrix = self.render_world_paint_matrix_with_wheel_projection(render_id, true);
                super::layout::project_paint_matrix_rect(matrix, rect)
            } else {
                project_semantic_rect(world, rect)
            }
        };
        if let Some(clips) = &render.parent_sliver_layers {
            for placement in clips.iter() {
                if placement.hides_semantics() {
                    return;
                }
                let Some(rect) = placement.approximate_clip() else {
                    continue;
                };
                let clip = project_clip(rect);
                semantic_bounds_clip = Some(
                    semantic_bounds_clip
                        .map_or(clip, |outer| outer.intersection(clip).unwrap_or_default()),
                );
            }
        }
        let direct_sliver = entry
            .parent
            .and_then(|parent| self.elements.get(parent.0))
            .filter(|parent| matches!(parent.widget.kind(), WidgetKind::SliverViewport { .. }))
            .and_then(|parent| {
                parent
                    .children
                    .iter()
                    .position(|child| *child == element)
                    .map(|slot| (parent, slot))
            });
        // A viewport can give its direct child an index, and so a node.
        let transparent = direct_sliver.is_none() && never_has_semantic_node(entry);
        let cached_bounds = (!transparent
            && (sliver_window.is_some() || semantic_bounds_clip.is_some()))
        .then(|| self.semantic_bounds(render_id, world, child_world, needs_projection));
        let mut outside_semantic_scope = false;
        if let Some(mut window) = sliver_window {
            // Only a direct sliver, or an ensured one, answers for its box.
            let ensured = entry.widget.semantic_properties().ensures_sliver_semantics;
            let in_window = !(ensured || direct_sliver.is_some())
                || semantic_clip_overlaps(
                    window.cache,
                    project_semantic_rect(world, Rect::from_origin_size(Offset::ZERO, render.size)),
                );
            if !in_window && ensured {
                // An explicitly ensured off-cache sliver must keep its
                // descendants, not just its direct wrapper.
                sliver_window = None;
            } else {
                if !in_window && direct_sliver.is_some() {
                    // The direct sliver itself has no viewport/cache coverage.
                    return;
                }
                if window.visible.is_some()
                    && let Some((parent, slot)) = direct_sliver
                    && let Some(clip) = self.sliver_semantic_paint_clip(parent, slot, parent_world)
                {
                    window.visible = Some(clip);
                    sliver_window = Some(window);
                }
                if let Some(visible) = window.visible
                    && viewport_clip != Some(visible)
                {
                    viewport_clip = Some(viewport_clip.map_or(visible, |ancestor| {
                        ancestor.intersection(visible).unwrap_or_default()
                    }));
                }
                // For boxes below the sliver, cull the projected node, not
                // the branch. A later transform can move a descendant back
                // into the cache even when this wrapper's box is outside it.
                outside_semantic_scope = cached_bounds
                    .is_some_and(|bounds| !semantic_clip_overlaps(window.cache, bounds));
            }
        }
        outside_semantic_scope |= semantic_bounds_clip.is_some_and(|clip| {
            cached_bounds.is_some_and(|bounds| !semantic_clip_overlaps(clip, bounds))
        });
        let semantic_bounds = || {
            let bounds = cached_bounds.unwrap_or_else(|| {
                self.semantic_bounds(render_id, world, child_world, needs_projection)
            });
            let bounds = semantic_bounds_clip.map_or(bounds, |clip| {
                if needs_projection {
                    let local = self.semantic_local_bounds(render_id, render.size);
                    let matrix = self.projected_semantic_matrix(render_id);
                    // Flutter carries the approximate clip in the semantic
                    // parent's space, then intersects in the child's
                    // space before publishing the projected rectangle.
                    matrix.inverse().map_or(Rect::default(), |inverse| {
                        let local_clip = super::layout::project_paint_matrix_rect(inverse, clip);
                        local
                            .intersection(local_clip)
                            .map_or(Rect::default(), |visible| {
                                super::layout::project_paint_matrix_rect(matrix, visible)
                            })
                    })
                } else {
                    clip.intersection(bounds).unwrap_or_default()
                }
            });
            // Only the published accessibility bounds take the viewport
            // intersection. Show-on-screen still needs the whole target,
            // including the portion this viewport has not exposed yet.
            let visible = viewport_clip
                .and_then(|clip| clip.intersection(bounds))
                .filter(|visible| visible.size.width > 0. && visible.size.height > 0.)
                .unwrap_or(bounds);
            (visible, (visible != bounds).then_some(bounds))
        };
        let child_bounds_clip = if let Some(local_clip) = render
            .object
            .layers
            .approximate_box_paint_clip(render.object.kind(), render.size)
        {
            let clip = project_clip(local_clip);
            Some(semantic_bounds_clip.map_or(clip, |ancestor| {
                ancestor.intersection(clip).unwrap_or_default()
            }))
        } else {
            semantic_bounds_clip
        };
        let child_sliver_window = match render.object.kind() {
            RenderKind::SliverViewport { config } => {
                let visible = (config.clip_behavior != incular_config::Clip::None).then(|| {
                    project_semantic_rect(world, Rect::from_origin_size(Offset::ZERO, render.size))
                });
                let cache = project_semantic_rect(
                    world,
                    sliver_semantics_cache_clip(config.axis, render.size, config.cache_extent),
                );
                let cache = sliver_window.map_or(cache, |outer| {
                    outer.cache.intersection(cache).unwrap_or_default()
                });
                Some(SemanticSliverWindow { visible, cache })
            }
            // A transformed descendant can leave the cache even while
            // its sliver's own layout box remains inside. Evaluate the
            // same world-space window throughout the subtree.
            _ => sliver_window,
        };
        let child_viewport_clip = match render.object.kind() {
            RenderKind::Scroll { clip_behavior, .. }
                if *clip_behavior != incular_config::Clip::None =>
            {
                let bounds =
                    project_semantic_rect(world, Rect::from_origin_size(Offset::ZERO, render.size));
                Some(viewport_clip.map_or(bounds, |outer| {
                    outer.intersection(bounds).unwrap_or_default()
                }))
            }
            _ => viewport_clip,
        };
        let locale_scope = entry
            .widget
            .semantic_properties()
            .locale_for_subtree
            .as_ref()
            .map(|_| element)
            .or(locale_scope);
        let own_focus_block = effective_focus_block(entry, subtree_focus_blocked);
        let child_focus_blocked = own_focus_block == AccessibilityFocusBlockType::BlockSubtree;
        let retained_id = self.semantic_ids.get(&element).copied();
        let joins_text_merge = parent_text_merge != SemanticTextMerge::None
            && self.can_merge_text_fragment(element, entry, parent_text_merge);
        let action_fragments = if joins_text_merge || outside_semantic_scope {
            None
        } else {
            self.compatible_action_fragments(element, entry)
        };
        let focus_annotation = (!outside_semantic_scope)
            .then(|| super::focus::annotated_focus_node(entry.widget.kind()))
            .flatten();
        let gesture_label = (!joins_text_merge
            && !outside_semantic_scope
            && is_label_gesture_detector(entry.widget.kind()))
        .then(|| self.gesture_label(element))
        .flatten();
        // Whether the published node says something about a choice. If it only
        // moved, that is what its children give it now.
        let retained_choices = retained_id.filter(|_| !scope.content).map(|id| {
            self.semantics
                .node(id)
                .is_some_and(|node| choice_state_mask(&node.state) != 0)
        });
        let own_text_merge = if transparent || joins_text_merge || outside_semantic_scope {
            SemanticTextMerge::None
        } else if let Some((gesture, label, _)) = gesture_label {
            SemanticTextMerge::GestureLabel { gesture, label }
        } else if action_fragments.is_some() {
            SemanticTextMerge::CompatibleActions
        } else if retained_choices != Some(false)
            && can_own_implicit_container_labels(entry)
            && !entry.widget.semantic_properties().merge_inline_paragraph
            && !absorbs_descendant_semantics(entry)
            && (retained_choices.is_some() || self.has_compatible_choices(element, entry))
        {
            SemanticTextMerge::CompatibleChoices
        } else if entry.widget.semantic_properties().merge_inline_paragraph
            || can_own_blocked_labels(entry, own_focus_block)
            || can_own_validation_labels(entry)
            || can_own_button_labels(entry)
            || can_own_custom_action_labels(entry)
            || self.is_sliver_label_annotation_owner(element, entry)
        {
            SemanticTextMerge::CompatibleLabels
        } else if can_own_control_relations(entry) {
            SemanticTextMerge::CompatibleControls
        } else if can_own_hint_value(entry, own_focus_block) {
            let owns_value = entry
                .widget
                .semantic_properties()
                .explicit
                .as_ref()
                .and_then(|data| data.value.as_deref())
                .is_some_and(|value| !value.is_empty());
            let take_value = !owns_value
                && if let Some(retained) = retained_id.filter(|_| !scope.content) {
                    // Geometry alone cannot introduce or remove a value
                    // conflict. The owner already records an absorbed value.
                    self.semantics
                        .node(retained)
                        .and_then(|node| node.value.as_deref())
                        .is_some_and(|value| !value.is_empty())
                } else {
                    self.count_compatible_values(element, entry) < 2
                };
            SemanticTextMerge::HintAndValue {
                take_value,
                merge_labels: can_own_implicit_container_labels(entry),
            }
        } else if !entry.children.is_empty() && is_simple_semantic_text(entry) {
            SemanticTextMerge::NestedLabelAndHint
        } else if can_own_native_header(entry) {
            SemanticTextMerge::CompatibleNativeHeader
        } else {
            SemanticTextMerge::None
        };
        let child_text_merge = if joins_text_merge {
            parent_text_merge
        } else {
            own_text_merge
        };
        let joins_focus_annotation =
            merges_focus_labels && !self.focus_semantics_boundary(element, entry);
        let child_merges_focus_labels = focus_annotation.is_some() || joins_focus_annotation;
        let visit_children = |work: &mut SemanticVisits, visits: ChildVisits| {
            let children = self.semantic_children(element, entry);
            if children.is_empty() {
                return;
            }
            // A sliver anchor's own children come first; the grouped ones
            // after them sit in the viewport's space, beside the anchor.
            let (own, grouped) = children.split_at(children.len().min(entry.children.len()));
            let entered = |child: &ElementId| !visits.only_marked || self.semantics_marked(*child);
            let context = VisitContext {
                parent: visits.parent,
                collection: visits.collection,
                locale_scope,
                inherited_tags: visits.inherited_tags,
                force_content: visits.force_content,
                force_bounds: visits.force_bounds,
                subtree_focus_blocked: child_focus_blocked,
                parent_text_merge: child_text_merge,
                merges_focus_labels: child_merges_focus_labels,
                needs_projection: projected_children,
                viewport_clip: child_viewport_clip,
                semantic_bounds_clip: child_bounds_clip,
                sliver_window: child_sliver_window,
                parent_world: child_world,
            };
            if !grouped.is_empty() {
                work.push_all(
                    grouped.iter().rev().copied().filter(entered),
                    VisitContext {
                        sliver_window,
                        parent_world,
                        ..context.clone()
                    },
                );
            }
            work.push_all(own.iter().rev().copied().filter(entered), context);
        };
        let retained = retained_id.is_some();
        // Being placed or scrolled anew carries the children along, but a new
        // transform of theirs, or a turning wheel, can put one before another.
        let order_stands = scope.clean_below
            && !scope.subtree_content
            && (!scope.moved
                || self.content_transform(render_id).is_none()
                    && render.wheel_state().is_none()
                    && !matches!(render.object.kind(), RenderKind::Follower { .. }));
        if !scope.content && retained && !outside_semantic_scope {
            let next_tag_scope = ChildTagScope::for_children(None, entry, true);
            // Nothing but geometry changed here or below, so the retained
            // node keeps its role, text, state and actions. A node with a
            // retained id always emitted a node, so its descendants inherit
            // no collection.
            if semantic_parent != RETAINED_LIST {
                edges.push((semantic_parent, edges.len() as u32, element));
            }
            let regroups = self.regroups_sliver_semantics(entry);
            let table = matches!(entry.widget.kind(), WidgetKind::Table { .. });
            let paragraph_parts = entry.widget.semantic_properties().paragraph_parts.is_some()
                || self.editable_has_semantic_fragments(render_id);
            let reorder = scope.descendant_bounds
                && self.semantic_reading_direction(element).is_some()
                && self
                    .semantic_ids
                    .get(&element)
                    .and_then(|id| self.semantics.node(*id))
                    .is_some_and(|node| node.children.len() > 1);
            if !scope.own_bounds && !regroups && !reorder && !table && !paragraph_parts {
                // The node only lies on the path to a marked one: its bounds
                // and its child list stand, and only its marked children
                // are entered.
                visit_children(
                    work,
                    ChildVisits {
                        parent: RETAINED_LIST,
                        collection: None,
                        inherited_tags: next_tag_scope,
                        force_content: false,
                        force_bounds: false,
                        only_marked: true,
                    },
                );
                return;
            }
            // Its bounds and child list are written.
            let (bounds, reveal_bounds) = semantic_bounds();
            out.nodes.push(Collected::Bounds {
                element,
                bounds,
                reveal_bounds,
                hidden: viewport_clip.map(|clip| {
                    entry
                        .widget
                        .semantic_properties()
                        .explicit
                        .as_ref()
                        .is_some_and(|explicit| explicit.state.hidden)
                        || !semantic_clip_overlaps(clip, bounds)
                }),
                order_stands,
            });
            visit_children(
                work,
                ChildVisits {
                    parent: (out.len() - 1) as u32,
                    collection: None,
                    inherited_tags: next_tag_scope,
                    force_content: regroups,
                    force_bounds: scope.bounds_below || regroups,
                    only_marked: false,
                },
            );
            return;
        }
        // IndexedSemantics supplies one explicit index. It overrides automatic
        // sliver indexing and travels through transparent wrappers unless
        // this item needs its own node to hold separate child boundaries.
        let mut collection = collection;
        let explicit_index = match (entry.widget.kind(), entry.widget.key()) {
            (WidgetKind::IndexedSemantics { index, .. }, _) => Some(Some(*index)),
            // Grid rows are only a materialization detail. Each retained
            // tile carries its absolute logical index or the delegate's
            // opt-out. Neither should inherit the synthetic row index.
            (_, Some(Key::GridCell(index))) if collection.is_some() => {
                Some((!entry.widget.omits_sliver_collection_index()).then_some(*index))
            }
            _ => None,
        };
        if let Some(index) = explicit_index {
            collection = Some(SemanticCollectionContext {
                item_index: index,
                set_size: index.and(collection.and_then(|context| context.set_size)),
            });
        } else if collection.is_none()
            && let Some((parent, slot)) = direct_sliver
            && let WidgetKind::SliverViewport { config } = parent.widget.kind()
        {
            let recorded_index = parent.sliver_child_semantic_indices().get(slot).copied();
            let (item_index, set_size) =
                if recorded_index == Some(None) || entry.widget.omits_sliver_collection_index() {
                    // An explicit omission in the layout survives transparent
                    // viewport wrappers, including the per-row MediaQuery.
                    (None, None)
                } else if config.semantic_indices_skip_separators {
                    // The viewport explicitly left separators unindexed.
                    // Never restore their physical slot through the fallback.
                    let index = recorded_index.flatten();
                    (index, index.and(config.semantic_child_count))
                } else {
                    (
                        recorded_index.unwrap_or_else(|| {
                            parent
                                .sliver_child_ids()
                                .get(slot)
                                .filter(|id| !crate::scrolling::is_semantics_anchor(**id))
                                .and_then(|id| id.item_index())
                        }),
                        config.delegate.child_count(),
                    )
                };
            collection = Some(SemanticCollectionContext {
                item_index,
                set_size,
            });
        }
        // The node of another element has this one's semantics, and they stand.
        let absorbed = !scope.content && self.absorbed_semantics.owner(element).is_some();
        if (transparent || absorbed) && !retained {
            visit_children(
                work,
                ChildVisits {
                    parent: semantic_parent,
                    collection,
                    inherited_tags,
                    force_content: scope.subtree_content,
                    force_bounds: scope.bounds_below,
                    only_marked: semantic_parent == RETAINED_LIST
                        && !scope.subtree_content
                        && !scope.bounds_below,
                },
            );
            return;
        }
        let properties = entry.widget.semantic_properties();
        let (mut role, mut default_label, mut value, mut state, mut actions) = match entry
            .widget
            .kind()
        {
            WidgetKind::Button(spec) => (
                Some(SemanticRole::Button),
                widget_text(&entry.widget),
                None,
                SemanticState {
                    enabled: spec.enabled,
                    has_enabled_state: true,
                    focused: self.button_state_live(render_id).focused,
                    focusable: spec.enabled || spec.focusable_when_disabled,
                    ..SemanticState::default()
                },
                if spec.has_callback && spec.enabled {
                    actions_with_room(&[SemanticActionKind::Focus, SemanticActionKind::Activate])
                } else {
                    actions_with_room(&[SemanticActionKind::Focus])
                },
            ),
            WidgetKind::Table { .. } => (
                Some(SemanticRole::Table),
                None,
                None,
                SemanticState {
                    container: true,
                    ..SemanticState::default()
                },
                Vec::new(),
            ),
            WidgetKind::Text { .. } if properties.merge_inline_paragraph => (
                Some(SemanticRole::Text),
                None,
                None,
                SemanticState::default(),
                vec![],
            ),
            WidgetKind::Text { .. } if properties.paragraph_parts.is_some() => (
                Some(SemanticRole::GenericContainer),
                None,
                None,
                SemanticState {
                    container: true,
                    explicit_child_nodes: true,
                    ..SemanticState::default()
                },
                Vec::new(),
            ),
            WidgetKind::Text { text, .. } => (
                Some(SemanticRole::Text),
                Some(text.clone()),
                None,
                SemanticState::default(),
                vec![],
            ),
            WidgetKind::SelectableText { text, .. } => (
                Some(SemanticRole::Text),
                Some(text.clone()),
                None,
                SemanticState {
                    focusable: true,
                    focused: self.selectable_text_state_live(render_id).focused,
                    ..SemanticState::default()
                },
                actions_with_room(&[SemanticActionKind::Focus]),
            ),
            WidgetKind::Image { .. } if entry.widget.semantic_properties().label.is_some() => (
                Some(SemanticRole::Image),
                None,
                None,
                SemanticState::default(),
                vec![],
            ),
            WidgetKind::TextField(spec)
                if spec.literal_spans.is_some()
                    && self.editable_has_semantic_fragments(render_id) =>
            {
                (
                    Some(SemanticRole::GenericContainer),
                    None,
                    None,
                    SemanticState::default(),
                    Vec::new(),
                )
            }
            WidgetKind::TextField(spec) => {
                let (role, value, state, actions) =
                    self.editor_semantics(element, entry, render, spec);
                (Some(role), None, Some(value), state, actions)
            }
            WidgetKind::SliverViewport { config }
                if config.controller.is_fixed_viewport_offset() =>
            {
                // A raw fixed offset is placement, not a scrollable control.
                // Keep the viewport's semantic children and clipping, but do
                // not publish a scroll position or actions a host cannot use.
                (
                    Some(SemanticRole::GenericContainer),
                    None,
                    None,
                    SemanticState::default(),
                    Vec::new(),
                )
            }
            WidgetKind::Scroll { .. }
            | WidgetKind::SliverViewport { .. }
            | WidgetKind::ListWheelScrollView { .. } => {
                let (state, actions) = semantic_scroll_state_and_actions(render.object.kind());
                (Some(SemanticRole::ScrollView), None, None, state, actions)
            }
            WidgetKind::TwoDimensionalScrollView { .. }
                if let RenderKind::TwoDimensionalScrollView { config } = render.object.kind()
                    && !config.exclude_from_semantics =>
            {
                let [_, (controller, axis, reverse, physics)] = config.scroll_interactions();
                let (state, actions) =
                    semantic_scroll_position(controller, axis, reverse, None, physics);
                (Some(SemanticRole::ScrollView), None, None, state, actions)
            }
            WidgetKind::IndexedSemantics { .. }
                if scope.content
                    && !outside_semantic_scope
                    && self.indexed_item_has_independent_children(element, entry) =>
            {
                (
                    Some(SemanticRole::GenericContainer),
                    None,
                    None,
                    SemanticState::default(),
                    vec![],
                )
            }
            kind @ (WidgetKind::Gesture { .. } | WidgetKind::RawInput { .. }) => {
                let actions: Vec<_> = self.gesture_actions(element, entry, kind).collect();
                (
                    (!actions.is_empty()).then_some(SemanticRole::GenericContainer),
                    None,
                    None,
                    SemanticState::default(),
                    actions,
                )
            }
            _ => (None, None, None, SemanticState::default(), vec![]),
        };
        // An action-only annotation also creates a node.
        if role.is_none()
            && (properties.merge_descendants || !properties.callbacks.custom.is_empty())
        {
            role = Some(SemanticRole::GenericContainer);
        }
        let mut merged = MergedSemanticSummary::default();
        merged.add_custom_actions(&properties.callbacks);
        if let Some((gesture, label, actions)) = gesture_label {
            let source = self.element_live(label, "gesture label stays mounted");
            if let Some(text) = element_own_label(source) {
                merged.add_label(
                    &text,
                    self.semantic_label_direction(label, source),
                    element_label_attributes(source),
                );
            }
            // A gesture that owns the node has already advertised its own
            // actions. A Focus owner is borrowing its descendant's actions.
            if gesture != element && !self.pointer_actions_blocked(gesture) {
                merged.standard_actions |= u32::from(actions);
            }
        }
        if let Some(node) = focus_annotation {
            if gesture_label.is_none() {
                for &child in self.visible_semantic_children(element, entry).iter() {
                    self.push_focus_label_fragments(child, &mut merged);
                }
            }
            if self.can_request_focus(element) || !merged.label.is_empty() {
                role.get_or_insert(SemanticRole::GenericContainer);
            }
            state.focused = node.has_primary_focus();
        } else if joins_focus_annotation && matches!(entry.widget.kind(), WidgetKind::Text { .. }) {
            role = None;
        }
        let explicitly_merges = absorbs_descendant_semantics(entry);
        let mut merged_hints = MergedNestedHints::default();
        if properties.merge_inline_paragraph
            && own_text_merge == SemanticTextMerge::CompatibleLabels
            && focus_annotation.is_none()
        {
            self.push_ordered_inline_paragraph_labels(
                element,
                &mut merged,
                Self::push_compatible_labels,
            );
        } else if (explicitly_merges
            || matches!(
                own_text_merge,
                SemanticTextMerge::CompatibleLabels
                    | SemanticTextMerge::CompatibleChoices
                    | SemanticTextMerge::NestedLabelAndHint
                    | SemanticTextMerge::HintAndValue {
                        merge_labels: true,
                        ..
                    }
            ))
            && focus_annotation.is_none()
        {
            if let Some(own) = element_own_label(entry) {
                merged.add_label(
                    &own,
                    self.semantic_label_direction(element, entry),
                    element_label_attributes(entry),
                );
            } else {
                merged.direction = entry
                    .widget
                    .semantic_properties()
                    .explicit
                    .as_ref()
                    .and_then(|node| node.state.text_direction);
            }
            if own_text_merge == SemanticTextMerge::NestedLabelAndHint {
                merged_hints.direction = self.semantic_label_direction(element, entry);
                merged.direction = merged.direction.or(merged_hints.direction);
                let own = properties.explicit.as_ref().unwrap();
                if let Some(hint) = &own.description {
                    merged_hints.text.push_str(hint);
                    if let Some(attributes) = &own.state.text_attributes {
                        merged_hints.attributes.clone_from(&attributes.hint);
                    }
                }
            }
            let used_delegate =
                explicitly_merges && self.append_configured_merged_children(element, &mut merged);
            if !used_delegate {
                let visible;
                let children = if own_text_merge == SemanticTextMerge::NestedLabelAndHint
                    && let Some((merge_up, _, _)) =
                        self.child_configuration_routes.delegate(element)
                {
                    merge_up
                } else {
                    visible = self.visible_semantic_children(element, entry);
                    &visible
                };
                for &child in children {
                    if explicitly_merges {
                        self.push_merged_semantics(child, &mut merged);
                    } else if own_text_merge == SemanticTextMerge::CompatibleChoices {
                        self.push_compatible_choices(child, &mut merged);
                    } else if own_text_merge == SemanticTextMerge::NestedLabelAndHint {
                        self.push_nested_semantic_text(child, &mut merged, &mut merged_hints);
                    } else {
                        self.push_compatible_labels(child, &mut merged);
                    }
                }
            }
        }
        if own_text_merge == SemanticTextMerge::CompatibleControls {
            for &child in self.visible_semantic_children(element, entry).iter() {
                self.push_compatible_controls(child, &mut merged.controls_nodes);
            }
        }
        if own_text_merge == SemanticTextMerge::CompatibleNativeHeader
            && self
                .visible_semantic_children(element, entry)
                .iter()
                .any(|&child| self.has_compatible_native_header(child))
        {
            merged
                .annotation_flags
                .set(SemanticAnnotationFlag::Header, true);
        }
        if let Some(fragments) = action_fragments {
            if let Some(own) = element_own_label(entry) {
                merged.add_label(
                    &own,
                    self.semantic_label_direction(element, entry),
                    element_label_attributes(entry),
                );
            }
            for (child, mask) in fragments {
                let source =
                    self.element_live(child, "compatible action fragment must remain live");
                if let Some(label) = element_own_label(source) {
                    merged.add_label(
                        &label,
                        self.semantic_label_direction(child, source),
                        element_label_attributes(source),
                    );
                }
                if !self.pointer_actions_blocked(child) {
                    merged.standard_actions |= u32::from(mask);
                }
            }
        }
        let mut merged_label = (!merged.label.is_empty()).then_some(merged.label);
        if let Some(explicit) = &entry.widget.semantic_properties().explicit {
            if explicit.role == SemanticRole::GenericContainer && role.is_some() {
                // A role-less Semantics wrapper over a widget that has its
                // own role (a Button, a Text): keep that role, state and
                // actions, and overlay only the metadata the wrapper set.
                default_label = explicit.label.clone().or(default_label);
                value = explicit.value.clone().or(value);
                overlay_semantic_state(&mut state, &explicit.state);
                for action in &explicit.actions {
                    if !actions.contains(action) {
                        actions.push(*action);
                    }
                }
            } else {
                role = Some(explicit.role);
                default_label = explicit.label.clone().or(default_label);
                value = explicit.value.clone().or(value);
                let enabled = explicit.state.enabled_state().or(state.enabled_state());
                // Focus lives in the retained control, not in its description.
                let focused = state.focused;
                state = explicit.state.clone();
                state.set_enabled_state(enabled);
                if state.declared_focused.is_none() {
                    state.focused |= focused;
                }
                // A built-in control's annotation replaces what it does. A
                // detector's callbacks stand beside the role around them.
                let detected =
                    std::mem::replace(&mut actions, actions_with_room(&explicit.actions));
                if is_label_gesture_detector(entry.widget.kind()) {
                    for action in detected {
                        if !actions.contains(&action) {
                            actions.push(action);
                        }
                    }
                }
            }
        }
        apply_routed_semantic_value(merged.routed_value.take(), &mut value, &mut state);
        if let Some(values) = merged.slider_values.take() {
            if role == Some(SemanticRole::GenericContainer) {
                role = Some(SemanticRole::Slider);
            }
            values.apply(&mut state);
        }
        if explicitly_merges
            && role == Some(SemanticRole::GenericContainer)
            && let Some(editor) = merged.text_editor.unique()
            && let Some(editor_entry) = self.elements.get(editor.0)
            && let WidgetKind::TextField(spec) = editor_entry.widget.kind()
            && let Some(editor_render) = self.renders.get(editor_entry.render.0)
        {
            let (editor_role, editor_value, mut editor_state, editor_actions) =
                self.editor_semantics(editor, editor_entry, editor_render, spec);
            role = Some(editor_role);
            value.get_or_insert(editor_value);
            overlay_semantic_state(&mut editor_state, &state);
            state = editor_state;
            if !self.pointer_actions_blocked(editor) {
                for (bit, action) in MERGED_BOUND_ACTIONS.into_iter().enumerate() {
                    if merged_editor_action(action) && editor_actions.contains(&action) {
                        merged.standard_actions |= 1 << (MERGEABLE_SEMANTIC_ACTIONS.len() + bit);
                    }
                }
            }
        }
        if properties.label.is_none()
            && properties
                .explicit
                .as_ref()
                .is_none_or(|explicit| explicit.label.is_none())
            && let Some(attributes) = &properties.implicit_text_attributes
        {
            match &mut state.text_attributes {
                Some(current) => Arc::make_mut(current).label.clone_from(&attributes.label),
                None => state.text_attributes = Some(attributes.clone()),
            }
        }
        if merged_label.is_some()
            && (!merged.label_attributes.is_empty() || state.text_attributes.is_some())
        {
            let attributes = Arc::make_mut(state.text_attributes.get_or_insert_with(Arc::default));
            attributes.label = merged.label_attributes;
            if attributes.is_empty() {
                state.text_attributes = None;
            }
        }
        let mut description = properties.description.clone().or_else(|| {
            properties
                .explicit
                .as_ref()
                .and_then(|explicit| explicit.description.clone())
        });
        state.text_direction = state.text_direction.or(merged.direction).or_else(|| {
            let has_text = default_label.is_some()
                || merged_label.is_some()
                || properties.label.is_some()
                || value.is_some()
                || description.is_some()
                || state.tooltip.is_some()
                || state.increased_value.is_some()
                || state.decreased_value.is_some();
            // The WidgetsApp navigation scope carries the locale's reading
            // direction even when it has no label. Its inner route boundary
            // remains directionless unless it has its own text.
            (has_text || properties.navigation_scope_autofocus)
                .then(|| self.semantic_label_direction(element, entry))
                .flatten()
        });
        if own_text_merge == SemanticTextMerge::NestedLabelAndHint && !merged_hints.text.is_empty()
        {
            description = Some(merged_hints.text);
            if !merged_hints.attributes.is_empty() || state.text_attributes.is_some() {
                Arc::make_mut(state.text_attributes.get_or_insert_with(Arc::default)).hint =
                    merged_hints.attributes;
            }
            state.text_direction = state.text_direction.or(merged_hints.direction);
        }
        if let SemanticTextMerge::HintAndValue { take_value, .. } = own_text_merge {
            let field_policy = SemanticTextMerge::HintAndValue {
                take_value,
                merge_labels: false,
            };
            let mut fields = MergedSemanticFields {
                direction: state.text_direction,
                ..MergedSemanticFields::default()
            };
            if let Some(hint) = description.as_deref() {
                fields.hint.push_str(hint);
                if let Some(attributes) = &state.text_attributes {
                    fields.hint_attributes.clone_from(&attributes.hint);
                }
            }
            for &child in self.visible_semantic_children(element, entry).iter() {
                self.push_compatible_hint_value(child, field_policy, &mut fields);
            }
            if !fields.hint.is_empty() {
                description = Some(fields.hint);
            }
            if let Some(taken) = fields.value {
                value = Some(taken);
                if !fields.value_attributes.is_empty() || state.text_attributes.is_some() {
                    Arc::make_mut(state.text_attributes.get_or_insert_with(Arc::default)).value =
                        fields.value_attributes;
                }
            }
            if !fields.hint_attributes.is_empty() || state.text_attributes.is_some() {
                Arc::make_mut(state.text_attributes.get_or_insert_with(Arc::default)).hint =
                    fields.hint_attributes;
            }
            state.text_direction = fields.direction;
        }
        // Flutter absorption preserves the parent's level if present.
        // Otherwise the first descendant with a heading supplies it.
        state.set_enabled_state(merge_tristate(state.enabled_state(), merged.enabled));
        state.checked = merge_checked_state(state.checked, merged.checked);
        if let Some(selected) = merge_tristate(selected_state(&state), merged.selected) {
            state.has_selected_state = true;
            state.selected = selected;
        }
        state.expanded = merge_tristate(state.expanded, merged.expanded);
        state.toggled = merge_tristate(state.toggled, merged.toggled);
        state.set_required_state(merge_tristate(state.required_state(), merged.required));
        if state.hit_test_behavior == SemanticsHitTestBehavior::Defer {
            state.hit_test_behavior = merged.hit_test;
        }
        if !merged.tags.is_empty() {
            let mut tags = std::mem::take(&mut state.tags).into_vec();
            for tag in merged.tags {
                if !tags.contains(&tag) {
                    tags.push(tag);
                }
            }
            state.tags = tags.into_boxed_slice();
        }
        let mut metadata = incular_semantics::SemanticAnnotationMetadata {
            heading_level: state.heading_level,
            validation_result: state.validation_result,
        };
        metadata.absorb(incular_semantics::SemanticAnnotationMetadata {
            heading_level: merged.heading,
            validation_result: merged.validation,
        });
        state.heading_level = metadata.heading_level;
        state.validation_result = metadata.validation_result;
        state.annotation_flags = state.annotation_flags.merge(merged.annotation_flags);
        if state.input_type == SemanticsInputType::None {
            state.input_type = merged.input_type;
        }
        if let Some(controls) = &merged.controls_nodes {
            SemanticState::absorb_controls_nodes(&mut state.controls_nodes, controls);
        }
        state.accessibility_focus_block_type = own_focus_block.merge(merged.focus_block);
        if role == Some(SemanticRole::GenericContainer)
            && (state.heading_level.is_some()
                || state.annotation_flags.get(SemanticAnnotationFlag::Header) == Some(true))
        {
            role = Some(SemanticRole::Heading);
        }
        // A native adapter must never advertise an action that the retained
        // runtime cannot route to an existing controller/handler. Explicit
        // semantic metadata configures roles/state; the Semantics callbacks
        // below are the opt-in pathway for arbitrary painted controls.
        for action in [
            SemanticActionKind::Activate,
            SemanticActionKind::Increment,
            SemanticActionKind::Decrement,
            SemanticActionKind::ScrollForward,
            SemanticActionKind::ScrollBackward,
            SemanticActionKind::ScrollLeft,
            SemanticActionKind::ScrollRight,
            SemanticActionKind::ScrollUp,
            SemanticActionKind::ScrollDown,
            SemanticActionKind::LongPress,
            SemanticActionKind::SetText,
            SemanticActionKind::SetSelection,
        ] {
            if entry
                .widget
                .semantic_properties()
                .callbacks
                .supports(action)
                && !actions.contains(&action)
            {
                actions.push(action);
            }
        }
        // Flutter's owner can reveal a node through the renderer even
        // when ShowOnScreen is absent from its explicit action list.
        state.implicit_show_on_screen = role.is_some() && self.has_scroll_ancestor(element);
        let focus_blocked = state.accessibility_focus_block_type.blocks_focus();
        // A selection region uses paragraph-local focus internally to route
        // pointer and keyboard selection. Flutter excludes the region focus
        // wrapper from semantics and does not add a Focus action to each Text.
        let selection_routing_only = matches!(
            entry.widget.kind(),
            WidgetKind::Text { .. } | WidgetKind::SelectionArea { .. }
        );
        let keyboard_target =
            !focus_blocked && !selection_routing_only && self.can_request_focus(element);
        let declared_focusable = state.declared_input_focusable();
        state.focusable = !focus_blocked
            && declared_focusable.unwrap_or(
                keyboard_target
                    || state.focusable
                    || merged.focusable
                    || (focus_annotation.is_none() && state.focused),
            );
        if let Some(focused) = state.declared_focused {
            state.focused = focused;
        } else if merged.focused {
            state.focused = true;
        }
        if !state.focusable
            || (focus_annotation.is_some() && !keyboard_target && declared_focusable.is_none())
        {
            // The independent retained keyboard focus is not changed.
            state.focused = false;
        }
        let bound_focus = !focus_blocked
            && entry
                .widget
                .semantic_properties()
                .callbacks
                .supports(SemanticActionKind::Focus);
        let keyboard_focus = keyboard_target
            && declared_focusable != Some(false)
            && (focus_annotation.is_none() || self.focus_semantic_actions_enabled);
        let merged_focus = !focus_blocked && declared_focusable != Some(false);
        // An editor is focusable but does not advertise the action, which
        // belongs to the text field a design system builds around it.
        let is_editor = matches!(entry.widget.kind(), WidgetKind::TextField(_));
        let focus_action = bound_focus
            || (keyboard_focus && !is_editor)
            || (merged_focus && merged.keyboard_focus_action);
        let implicit_focus = !focus_action
            && ((keyboard_focus && is_editor) || (merged_focus && merged.implicit_focus));
        state.blocked_user_actions = Default::default();
        let has_user_actions = focus_action
            || state.implicit_show_on_screen
            || !actions.is_empty()
            || merged.standard_actions != 0
            || !merged.custom_actions.is_empty()
            || absorbs_descendant_semantics(entry);
        if has_user_actions && self.pointer_actions_blocked(element) {
            // Flutter's blocking configuration masks user actions, not the
            // node or its focusable/focused flags. Accessibility focus
            // lifecycle notifications are separate from our user actions.
            for &action in &actions {
                if semantic_action_is_executable(
                    entry.widget.kind(),
                    action,
                    &entry.widget.semantic_properties().callbacks,
                ) || self
                    .raw_default_gesture_callbacks(element, entry, action)
                    .is_some()
                {
                    state.blocked_user_actions.add(action);
                }
            }
            if focus_action {
                state.blocked_user_actions.add(SemanticActionKind::Focus);
            }
            for kind in merged_standard_actions(merged.standard_actions)
                .filter(|kind| !kind.is_accessibility_focus_notification())
            {
                state.blocked_user_actions.add(kind);
            }
            if merged.has_custom_callback {
                state.blocked_user_actions.add(SemanticActionKind::Custom);
            }
            actions.retain(|action| {
                action.is_accessibility_focus_notification()
                    && entry
                        .widget
                        .semantic_properties()
                        .callbacks
                        .supports(*action)
            });
            for kind in merged_standard_actions(merged.standard_actions)
                .filter(|kind| kind.is_accessibility_focus_notification())
            {
                if !actions.contains(&kind) {
                    actions.push(kind);
                }
            }
            state.custom_actions = Box::default();
            state.implicit_show_on_screen = false;
        } else {
            state.implicit_focus = implicit_focus;
            if focus_action && !actions.contains(&SemanticActionKind::Focus) {
                actions.push(SemanticActionKind::Focus);
            }
            actions.retain(|action| {
                if *action == SemanticActionKind::Focus {
                    return focus_action;
                }
                semantic_action_is_executable(
                    entry.widget.kind(),
                    *action,
                    &entry.widget.semantic_properties().callbacks,
                ) || self
                    .raw_default_gesture_callbacks(element, entry, *action)
                    .is_some()
            });
            if absorbs_descendant_semantics(entry)
                && !actions.contains(&SemanticActionKind::Activate)
                && self.semantic_activation_target(element).is_some()
            {
                actions.push(SemanticActionKind::Activate);
            }
            for kind in merged_standard_actions(merged.standard_actions) {
                if !actions.contains(&kind) {
                    actions.push(kind);
                }
            }
            merged.custom_actions.sort_unstable();
            merged.custom_actions.dedup();
            state.custom_actions = merged.custom_actions.into_boxed_slice();
            if merged.has_custom_callback {
                actions.push(SemanticActionKind::Custom);
            }
        }
        if let Some(members) = self.child_configuration_routes.group(element) {
            let mut group = MergedSemanticSummary::default();
            self.append_child_configuration_text(members, &mut group);
            apply_routed_semantic_value(group.routed_value, &mut value, &mut state);
            merged_label = (!group.label.is_empty()).then_some(group.label);
            state.text_direction = group.direction.or(state.text_direction);
            if !group.label_attributes.is_empty() || state.text_attributes.is_some() {
                Arc::make_mut(state.text_attributes.get_or_insert_with(Arc::default)).label =
                    group.label_attributes;
            }
        }
        if role.is_none()
            && collection.is_some_and(|context| context.item_index.is_some())
            && (direct_sliver.is_some()
                || matches!(entry.widget.kind(), WidgetKind::IndexedSemantics { .. }))
            && self.indexed_paint_only_item(entry)
        {
            role = Some(SemanticRole::GenericContainer);
        }
        if joins_text_merge
            || outside_semantic_scope
            || self.child_configuration_routes.omitted(element)
        {
            role = None;
        }
        if semantic_parent == RETAINED_LIST && role.is_some() != retained {
            // The parent's retained child list no longer describes this
            // node; see `collect_semantics`.
            *inconsistent = true;
            return;
        }
        let this_parent = if let Some(role) = role {
            let mut state = state;
            if let Some(view) = crate::platform_view::platform_view_marker(entry.widget.kind())
                && view.presentation
                && view.controller.is_created()
            {
                state.platform_view_id = Some(view.controller.id().0);
                state.hit_test_behavior = SemanticsHitTestBehavior::Transparent;
            }
            if let Some(tags) = inherited_tags.as_deref() {
                tags.apply(&mut state);
            }
            if entry.widget.semantic_properties().sliver_scroll_excluded {
                state.add_tag(crate::Viewport::exclude_from_scrolling_tag().clone());
            }
            if let Some(scope) = locale_scope {
                state.locale.clone_from(
                    &self
                        .element_live(scope, "semantic locale ancestor must remain live")
                        .widget
                        .semantic_properties()
                        .locale_for_subtree,
                );
            }
            if properties.traversal_parent.is_some() || properties.traversal_child.is_some() {
                state.traversal_links = Some(Arc::new(incular_semantics::SemanticTraversalLinks {
                    parent_identifier: properties.traversal_parent.clone(),
                    child_identifier: properties.traversal_child.clone(),
                }));
            }
            // A tree item declares its place among its siblings. The list that
            // lays the open rows out only knows their place on screen.
            let has_own_place = role == SemanticRole::TreeItem && state.item_index.is_some();
            if let Some(collection) = collection.filter(|_| !has_own_place) {
                if collection.item_index.is_some() {
                    state.item_index = collection.item_index;
                }
                if collection.set_size.is_some() {
                    state.set_size = collection.set_size;
                }
            }
            if semantic_parent != RETAINED_LIST {
                edges.push((semantic_parent, edges.len() as u32, element));
            }
            let (bounds, reveal_bounds) = semantic_bounds();
            state.hidden |= viewport_clip.is_some_and(|clip| !semantic_clip_overlaps(clip, bounds));
            out.push_full(SemanticBuild {
                element,
                role,
                label: merged_label.or_else(|| {
                    // An explicit label already took the default's place.
                    let explicit = entry.widget.semantic_properties().explicit.as_ref();
                    annotated_label(entry)
                        .filter(|_| explicit.is_none_or(|semantics| semantics.label.is_none()))
                        .map(str::to_owned)
                        .or(default_label)
                }),
                value,
                description,
                bounds,
                reveal_bounds,
                state,
                actions,
                order_stands,
            });
            (out.len() - 1) as u32
        } else {
            semantic_parent
        };
        // A Button deliberately merges its visual label/icon subtree into the
        // one control node. Other containers preserve logical child order.
        let child_collection = role.is_none().then_some(collection).flatten();
        let next_tag_scope = ChildTagScope::for_children(
            if role.is_none() { inherited_tags } else { None },
            entry,
            role.is_some(),
        );
        let regroups = self.regroups_sliver_semantics(entry);
        visit_children(
            work,
            ChildVisits {
                parent: this_parent,
                collection: child_collection,
                inherited_tags: next_tag_scope,
                force_content: scope.subtree_content || regroups,
                force_bounds: scope.bounds_below || regroups,
                // Below a retained child list a clean child has nothing to
                // lend.
                only_marked: this_parent == RETAINED_LIST
                    && !scope.subtree_content
                    && !scope.bounds_below
                    && !regroups,
            },
        );
    }

    /// Reorders each sibling group the way Flutter's
    /// `SemanticsNode._childrenInTraversalOrder` does: siblings form runs of
    /// compatible sort keys, a keyed run is ordered by key (ties keep widget
    /// order), and an unkeyed run keeps its place.
    ///
    /// A large group whose inputs did not change since the last pass, or that
    /// moved as a whole when its viewport scrolled, takes its previous order:
    /// one changed child re-collects its parent's whole child list, and
    /// sorting it costs a relative transform per sibling. When only the list
    /// changed, the children that stay in it keep their transforms.
    fn sort_sibling_groups(
        &self,
        edges: &mut [(u32, u32, ElementId)],
        builds: &Builds,
        same_order_inputs: bool,
        traversal_items: &mut Vec<TraversalItem>,
        orders: &mut FastHashMap<ElementId, SiblingOrder>,
        reordered: &mut Vec<(u32, u32, ElementId)>,
    ) {
        let epochs = (
            self.semantic_geometry_epoch,
            self.tracked.semantic_order_epoch,
        );
        if !orders.is_empty() {
            // A child may be out of its viewport's reach while it moves, and
            // so out of the group that would replace the order.
            for build in builds.iter().filter(|build| !build.order_stands()) {
                if let Entry::Occupied(order) = orders.entry(build.element())
                    && order.get().geometry_epoch != epochs.0
                {
                    order.remove();
                }
            }
        }
        let mut start = 0;
        while start < edges.len() {
            let parent = edges[start].0;
            let end = start
                + edges[start..]
                    .iter()
                    .take_while(|(group, _, _)| *group == parent)
                    .count();
            let build = builds.get(parent as usize);
            if end - start > 1
                && !(same_order_inputs
                    && build
                        .is_some_and(|build| self.keeps_child_order(&build, &edges[start..end])))
            {
                let parent = build.map(|build| build.element());
                let direction = parent.and_then(|parent| self.semantic_reading_direction(parent));
                let cached = parent.filter(|_| end - start >= SIBLING_ORDER_CACHE_MIN);
                let group = &mut edges[start..end];
                let mut previous = cached.and_then(|parent| orders.get_mut(&parent));
                if let Some(order) = &mut previous
                    && order.geometry_epoch != epochs.0
                    && !build.is_some_and(|build| build.order_stands())
                {
                    order.children.clear();
                    order.places.clear();
                }
                if let Some(order) = &mut previous
                    && order.direction == direction
                    && order.inputs_epoch == epochs.1
                    && order.children.len() == group.len()
                    && order
                        .children
                        .iter()
                        .zip(group.iter())
                        .all(|(child, (_, _, element))| child == element)
                {
                    reordered.clear();
                    reordered.extend(order.order.iter().map(|&index| group[index as usize]));
                    group.copy_from_slice(reordered);
                    order.geometry_epoch = epochs.0;
                } else {
                    // Edges arrive in visit order, by ascending sequence.
                    reordered.clear();
                    reordered.extend_from_slice(group);
                    let mut places =
                        previous.map_or_else(Vec::new, |order| std::mem::take(&mut order.places));
                    self.sort_sibling_group_fully(
                        parent,
                        direction,
                        group,
                        traversal_items,
                        &mut places,
                    );
                    if let Some(parent) = cached {
                        if orders.len() >= SIBLING_ORDER_CACHE_CAPACITY
                            && !orders.contains_key(&parent)
                        {
                            orders.clear();
                        }
                        let order = orders.entry(parent).or_default();
                        order.children.clear();
                        order
                            .children
                            .extend(reordered.iter().map(|&(_, _, element)| element));
                        order.order.clear();
                        order.order.extend(group.iter().map(|&(_, sequence, _)| {
                            let index = reordered
                                .binary_search_by_key(&sequence, |&(_, sequence, _)| sequence)
                                .expect("a reordered edge comes from its group");
                            u32::try_from(index).expect("a group has fewer than 2^32 children")
                        }));
                        order.places = places;
                        order.direction = direction;
                        (order.geometry_epoch, order.inputs_epoch) = epochs;
                    }
                }
            }
            start = end;
        }
    }

    /// Whether the published children of `build` are those of `group`, in
    /// that order, and nothing moved among them. Scrolling moves whole
    /// subtrees, where this holds for every node.
    fn keeps_child_order(
        &self,
        build: &Collected<&SemanticBuild>,
        group: &[(u32, u32, ElementId)],
    ) -> bool {
        build.order_stands()
            && self
                .semantic_ids
                .get(&build.element())
                .and_then(|id| self.semantics.node(*id))
                .is_some_and(|node| {
                    node.children.len() == group.len()
                        && node
                            .children
                            .iter()
                            .zip(group)
                            .all(|(id, (_, _, child))| self.semantic_ids.get(child) == Some(id))
                })
    }

    fn sort_sibling_group_fully(
        &self,
        parent: Option<ElementId>,
        direction: Option<TextDirection>,
        group: &mut [(u32, u32, ElementId)],
        traversal_items: &mut Vec<TraversalItem>,
        places: &mut Vec<TraversalItem>,
    ) {
        if let Some(parent) = parent
            && let Some(direction) = direction
            && !self.elements.get(parent.0).is_some_and(|entry| {
                entry
                    .widget
                    .semantic_properties()
                    .preserves_semantic_child_order
            })
        {
            self.sort_by_reading_order(parent, direction, group, traversal_items, places);
        }
        self.sort_sibling_group(group);
        // A modal's labeled dismissal follows its content for
        // accessibility traversal, but the original edge sequence
        // still drives point dispatch and blocking below the veil.
        let is_route_barrier = |&(_, _, element): &(u32, u32, ElementId)| {
            self.elements.get(element.0).is_some_and(|entry| {
                entry
                    .widget
                    .semantic_properties()
                    .navigation_barrier_after_content
            })
        };
        if group.iter().any(is_route_barrier) {
            group.compact_sort_by_key(is_route_barrier);
        }
    }

    fn semantic_reading_direction(&self, element: ElementId) -> Option<TextDirection> {
        self.elements
            .get(element.0)?
            .render_context
            .read::<TextDirection>()
    }

    fn semantic_label_direction(
        &self,
        element: ElementId,
        entry: &Element,
    ) -> Option<TextDirection> {
        entry
            .widget
            .semantic_properties()
            .explicit
            .as_ref()
            .and_then(|node| node.state.text_direction)
            .or_else(|| match entry.widget.kind() {
                WidgetKind::Text { text_direction, .. } => *text_direction,
                _ => None,
            })
            .or_else(|| self.semantic_reading_direction(element))
    }

    /// `places` holds what an earlier sort of this parent's children found,
    /// as far as it still holds, and receives what a later one may use.
    fn sort_by_reading_order(
        &self,
        parent: ElementId,
        direction: TextDirection,
        edges: &mut [(u32, u32, ElementId)],
        items: &mut Vec<TraversalItem>,
        places: &mut Vec<TraversalItem>,
    ) {
        items.clear();
        let known = std::mem::take(places);
        let Some(parent) = self.render_id(parent) else {
            return;
        };
        // Scrolling moves all children alike, which cannot reorder them.
        // Without that shift their places outlast it.
        let content = self.child_content_transform(parent);
        let shifts = content.is_translation();
        let mut lasting = shifts;
        let known_place = traversal::known_places(&known, edges);
        for (index, &edge) in edges.iter().enumerate() {
            let place = || {
                let render = self.render_id(edge.2)?;
                let size = self.renders.get(render.0)?.size;
                let (mut transform, descends) =
                    self.semantic_traversal_transform(render, parent)?;
                if !descends && shifts {
                    transform = content.inverse()?.then(transform);
                } else if descends && !shifts {
                    transform = content.then(transform);
                }
                Some((TraversalItem::new(edge, transform, size)?, descends))
            };
            let item = if let Some(item) = known_place(index) {
                debug_assert_eq!(
                    place(),
                    Some((item, true)),
                    "a kept sibling moved without a mark"
                );
                item
            } else {
                let Some((item, descends)) = place() else {
                    return;
                };
                lasting &= descends;
                item
            };
            items.push(item);
        }
        drop(known_place);
        if lasting && items.len() >= SIBLING_ORDER_CACHE_MIN {
            *places = known;
            places.clear();
            places.extend_from_slice(items);
        }
        traversal::order(items, direction);
        for (edge, item) in edges.iter_mut().zip(items.iter()) {
            *edge = item.edge;
        }
    }

    /// Where `child` is below `parent`, and whether it descends from it: then
    /// the transform is relative to the parent's content, otherwise to the
    /// parent itself.
    ///
    /// Ordinary semantic ancestry follows render ancestry, so accumulate the
    /// relative transform without allocating a world path per sibling.
    fn semantic_traversal_transform(
        &self,
        child: RenderObjectId,
        parent: RenderObjectId,
    ) -> Option<(CoreTransform, bool)> {
        let node = self.renders.get(child.0)?;
        let content = if self.content_transform(child).is_some()
            || matches!(node.object.kind(), RenderKind::Follower { .. })
        {
            self.child_content_transform(child)
        } else {
            CoreTransform::IDENTITY
        };
        let mut relative = self.render_placement(child, node).then(content);
        let mut cursor = node.parent;
        while let Some(ancestor) = cursor {
            if ancestor == parent {
                return Some((relative, true));
            }
            let node = self.renders.get(ancestor.0)?;
            relative = self.child_content_transform(ancestor).then(relative);
            relative = self.render_placement(ancestor, node).then(relative);
            cursor = node.parent;
        }
        // Traversal-grafted nodes, e.g. an overlay portal, may not descend
        // from their semantic parent in the render tree.
        let relative = self
            .render_world_transform(parent)
            .inverse()?
            .then(self.render_world_transform(child))
            .then(content);
        Some((relative, false))
    }

    /// The sort key the element's explicit semantics declares, if any.
    fn element_sort_key(&self, element: ElementId) -> Option<TraversalSortKey<'_>> {
        self.elements
            .get(element.0)
            .and_then(|entry| widget_sort_key(&entry.widget))
    }

    fn sort_sibling_group(&self, group: &mut [(u32, u32, ElementId)]) {
        if group
            .iter()
            .all(|(_, _, element)| self.element_sort_key(*element).is_none())
        {
            return;
        }
        // Runs are contiguous and each sorts in place; a run's members are
        // all compatible, so sorting it leaves the run boundaries intact.
        let mut run_start = 0;
        while run_start < group.len() {
            let mut run_end = run_start + 1;
            while run_end < group.len()
                && sort_keys_compatible(
                    self.element_sort_key(group[run_end - 1].2),
                    self.element_sort_key(group[run_end].2),
                )
            {
                run_end += 1;
            }
            if self.element_sort_key(group[run_start].2).is_some() {
                // A stable sort keeps widget order among equal keys.
                group[run_start..run_end].compact_sort_by(|a, b| {
                    let a = self.element_sort_key(a.2).expect("keyed sort run");
                    let b = self.element_sort_key(b.2).expect("keyed sort run");
                    a.compare_to(b).expect("compatible semantic sort run")
                });
            }
            run_start = run_end;
        }
    }

    /// Returns the laid-out sliver viewport's local semantics cache clip.
    /// This includes cached content on both sides of the visible viewport.
    #[must_use]
    pub fn viewport_semantics_cache_clip(&self, element: ElementId) -> Option<Rect> {
        let render = self.renders.get(self.render_id(element)?.0)?;
        let RenderKind::SliverViewport { config } = render.object.kind() else {
            return None;
        };
        if render.dirty.contains(DirtyFlags::LAYOUT) {
            return None;
        }
        Some(sliver_semantics_cache_clip(
            config.axis,
            render.size,
            config.cache_extent,
        ))
    }

    /// The current viewport's physical paint clip for an overlapping sliver,
    /// transformed from the viewport's local space, not the scrolled child's.
    fn sliver_semantic_paint_clip(
        &self,
        viewport: &Element,
        child_slot: usize,
        child_parent_world: CoreTransform,
    ) -> Option<Rect> {
        let render = self.renders.get(viewport.render.0)?;
        let RenderKind::SliverViewport { config } = render.object.kind() else {
            return None;
        };
        let child = *viewport.sliver_child_ids().get(child_slot)?;
        let geometry = config.delegate.reveal_geometry(child);
        let clip = config.overlap_paint_clip(render.constraints?, render.size, geometry)?;
        let unscroll = self.child_content_transform(viewport.render).inverse()?;
        let viewport_world = child_parent_world.then(unscroll);
        Some(project_semantic_rect(viewport_world, clip))
    }

    /// Whether a visible `element` sits in a scroll viewport, so an
    /// assistive technology may ask for it to be shown on screen.
    fn has_scroll_ancestor(&self, element: ElementId) -> bool {
        let mut current = self.elements.get(element.0).and_then(|entry| entry.parent);
        while let Some(parent) = current {
            let Some(entry) = self.elements.get(parent.0) else {
                return false;
            };
            match entry.widget.kind() {
                WidgetKind::Scroll { .. }
                | WidgetKind::ListWheelScrollView { .. }
                | WidgetKind::TwoDimensionalScrollView { .. } => {
                    return true;
                }
                WidgetKind::SliverViewport { config }
                    if !config.controller.is_fixed_viewport_offset() =>
                {
                    return true;
                }
                _ => {}
            }
            current = entry.parent;
        }
        false
    }

    /// Flutter's `showOnScreen`: the nearest viewport that allows an
    /// implicit reveal scrolls to the element's bounds. A viewport that
    /// declines passes the request to its ancestors without moving itself.
    pub fn semantic_show_on_screen(&self, element: ElementId) -> bool {
        let Some(node) = self
            .semantic_ids
            .get(&element)
            .and_then(|id| self.semantics.node(*id))
        else {
            return false;
        };
        let bounds = self
            .semantic_reveal_bounds
            .get(&element)
            .copied()
            .unwrap_or(node.bounds);
        self.reveal_semantic_bounds(element, bounds)
    }

    fn reveal_semantic_bounds(&self, element: ElementId, bounds: Rect) -> bool {
        let chain = self.scrollable_viewport_chain(element);
        let mut candidates = chain
            .into_iter()
            .filter(|(_, _, _, _, physics)| physics.allows_implicit_scrolling());
        let Some(first) = candidates.next() else {
            return false;
        };
        // A shrink-wrapped inner list can allow implicit scrolling but have
        // nowhere to scroll. Continue outward to a viewport that can reveal
        // its content instead of treating the inner list as the only target.
        let (viewport, controller, axis, reverse, _) = if first.1.max_offset()
            > first.1.min_offset()
        {
            first
        } else {
            candidates
                .find(|(_, controller, _, _, _)| controller.max_offset() > controller.min_offset())
                .unwrap_or(first)
        };
        let Some(view) = self
            .semantic_ids
            .get(&viewport)
            .and_then(|id| self.semantics.node(*id))
        else {
            return false;
        };
        let (start, end, view_start, view_end) = match axis {
            Axis::Vertical => (
                bounds.origin.y,
                bounds.origin.y + bounds.size.height,
                view.bounds.origin.y,
                view.bounds.origin.y + view.bounds.size.height,
            ),
            Axis::Horizontal => (
                bounds.origin.x,
                bounds.origin.x + bounds.size.width,
                view.bounds.origin.x,
                view.bounds.origin.x + view.bounds.size.width,
            ),
        };
        let sliver = self.sliver_reveal_geometry(viewport, element);
        let (view_start, view_end) = if reverse {
            let (leading, trailing) = sliver.reserve(-view_end, -view_start);
            (-trailing, -leading)
        } else {
            sliver.reserve(view_start, view_end)
        };
        // Flutter showInViewport clamps the current position between
        // both aligned offsets, regardless of which is smaller. When the
        // target is larger than the viewport, a viewport already within
        // that interval keeps seeing the same useful part of the target.
        let align_start = start - view_start;
        let align_end = end - view_end;
        let first = align_start.min(align_end);
        let last = align_start.max(align_end);
        let delta = if first > 0. {
            first
        } else if last < 0. {
            last
        } else {
            return true;
        };
        // A reversed viewport's offset grows toward the leading edge.
        let signed = if reverse { -delta } else { delta };
        let target = (controller.offset() + signed)
            .clamp(controller.min_offset(), controller.max_offset().max(0.0));
        controller.reveal_at(target);
        true
    }

    /// Whether `element` or anything below it is marked for this pass.
    fn semantics_marked(&self, element: ElementId) -> bool {
        self.elements
            .get(element.0)
            .and_then(|entry| self.renders.get(entry.render.0))
            .is_some_and(|render| render.subtree_needs_semantics)
    }

    /// The label and actions of a single accessible gesture chain. If the
    /// outer element is Focus, it can borrow that chain. Stop at independent
    /// annotations, nested focus targets, or sibling labels.
    fn gesture_label(&self, mut element: ElementId) -> Option<(ElementId, ElementId, u16)> {
        let mut entry = self.elements.get(element.0)?;
        if !is_label_gesture_detector(entry.widget.kind()) {
            return None;
        }
        if !has_only_gesture_label_metadata(&entry.widget) {
            return None;
        }
        let mut gesture = if super::focus::annotated_focus_node(entry.widget.kind()).is_some() {
            None
        } else {
            Some((element, self.gesture_action_mask(element, entry)?))
        };

        loop {
            let children = self.visible_semantic_children(element, entry);
            let [child] = children.as_ref() else {
                return None;
            };
            let child = *child;
            element = child;
            entry = self.elements.get(child.0)?;
            if !self.can_contribute_merged_semantics(entry)
                || !has_only_gesture_label_metadata(&entry.widget)
            {
                return None;
            }
            let kind = entry.widget.kind();
            match kind {
                WidgetKind::Text { .. } => {
                    return gesture.map(|(id, actions)| (id, child, actions));
                }
                kind if gesture.is_none() && is_label_gesture_detector(kind) => {
                    if super::focus::annotated_focus_node(kind).is_some() {
                        return None;
                    }
                    gesture = Some((child, self.gesture_action_mask(child, entry)?));
                }
                _ if self.focus_semantics_boundary(element, entry) => return None,
                _ => {}
            }
        }
    }

    fn gesture_action_mask(&self, element: ElementId, entry: &Element) -> Option<u16> {
        let kind = entry.widget.kind();
        let policy = entry.widget.semantic_properties().callbacks.gesture_policy;
        let callbacks = gesture_semantic_callbacks(kind);
        let mut mask = 0;
        for action in GestureSemanticPolicy::ACTIONS
            .into_iter()
            .filter(|&action| {
                callbacks.is_some_and(|callbacks| gesture_supports(callbacks, policy, action))
                    || self
                        .raw_default_gesture_callbacks(element, entry, action)
                        .is_some()
            })
        {
            let bit = MERGEABLE_SEMANTIC_ACTIONS
                .iter()
                .position(|&kind| kind == action)?;
            mask |= 1 << bit;
        }
        (mask != 0).then_some(mask)
    }

    pub(super) fn focus_gesture_action_target(
        &self,
        element: ElementId,
        action: SemanticActionKind,
    ) -> Option<ElementId> {
        let bit = MERGEABLE_SEMANTIC_ACTIONS
            .iter()
            .position(|&kind| kind == action)?;
        let (gesture, _, mask) = self.gesture_label(element)?;
        (gesture != element && mask & (1 << bit) != 0 && !self.pointer_actions_blocked(gesture))
            .then_some(gesture)
    }

    fn focus_semantics_boundary(&self, element: ElementId, entry: &Element) -> bool {
        let properties = entry.widget.semantic_properties();
        if properties.explicit.is_some()
            || (properties.paragraph_parts.is_some() && !properties.merge_inline_paragraph)
            || properties.merge_descendants
            || !properties.callbacks.custom.is_empty()
        {
            return true;
        }
        match entry.widget.kind() {
            WidgetKind::Text { .. } => self.is_selection_label(element),
            WidgetKind::Button(_)
            | WidgetKind::Table { .. }
            | WidgetKind::SelectableText { .. }
            | WidgetKind::TextField(_)
            | WidgetKind::Scroll { .. }
            | WidgetKind::ListWheelScrollView { .. }
            | WidgetKind::SliverViewport { .. } => true,
            WidgetKind::Image { .. } => properties.label.is_some(),
            kind @ (WidgetKind::Gesture { .. } | WidgetKind::RawInput { .. }) => {
                super::focus::annotated_focus_node(kind).is_some()
                    || gesture_semantic_callbacks(kind).is_some_and(|callbacks| {
                        GestureSemanticPolicy::ACTIONS.into_iter().any(|action| {
                            gesture_supports(callbacks, properties.callbacks.gesture_policy, action)
                        })
                    })
                    || GestureSemanticPolicy::ACTIONS.into_iter().any(|action| {
                        self.raw_default_gesture_callbacks(element, entry, action)
                            .is_some()
                    })
            }
            _ => false,
        }
    }

    fn push_focus_label_fragments(&self, element: ElementId, merged: &mut MergedSemanticSummary) {
        let Some(entry) = self.elements.get(element.0) else {
            return;
        };
        if !self.can_contribute_merged_semantics(entry)
            || self.focus_semantics_boundary(element, entry)
        {
            return;
        }
        if entry.widget.semantic_properties().merge_inline_paragraph {
            with_recursive_tree_stack(|| {
                self.push_ordered_inline_paragraph_labels(
                    element,
                    merged,
                    Self::push_focus_label_fragments,
                );
            });
            return;
        }
        if let WidgetKind::Text { text, .. } = entry.widget.kind() {
            merged.add_label(
                entry
                    .widget
                    .semantic_properties()
                    .label
                    .as_deref()
                    .unwrap_or(text),
                self.semantic_label_direction(element, entry),
                element_label_attributes(entry),
            );
        }
        with_recursive_tree_stack(|| {
            for &child in self.visible_semantic_children(element, entry).iter() {
                self.push_focus_label_fragments(child, merged);
            }
        });
    }

    /// A heading, ordered, or validating sliver annotation owns compatible
    /// text. This keeps the label on the node with its semantic properties
    /// without absorbing independent actions or explicit child nodes.
    fn sliver_label_annotation_candidate(&self, element: ElementId, entry: &Element) -> bool {
        let properties = entry.widget.semantic_properties();
        properties.explicit.as_ref().is_some_and(|annotation| {
            !annotation.state.explicit_child_nodes
                && (matches!(annotation.role, SemanticRole::Heading | SemanticRole::List)
                    || (annotation.role == SemanticRole::GenericContainer
                        && (annotation.state.sort_key.is_some()
                            || annotation.state.custom_sort_key.is_some()
                            || annotation.state.effective_validation_result()
                                != SemanticValidationResult::None
                            || ((annotation.state.container
                                || annotation.state.toggled.is_some())
                                && annotation.label.is_none()
                                && annotation.value.is_none()
                                && annotation.description.is_none()
                                && properties.tag_for_children.is_none()
                                && properties.locale_for_subtree.is_none()))))
        }) && entry.parent.is_some_and(|viewport| {
            self.elements.get(viewport.0).is_some_and(|parent| {
                matches!(parent.widget.kind(), WidgetKind::SliverViewport { .. })
            }) && self
                .viewport_sliver_child(viewport, element)
                .is_some_and(|(_, id)| crate::scrolling::is_semantics_anchor(id))
        })
    }

    fn is_sliver_label_annotation_owner(&self, element: ElementId, entry: &Element) -> bool {
        if !self.sliver_label_annotation_candidate(element, entry) {
            return false;
        }
        let annotation = entry
            .widget
            .semantic_properties()
            .explicit
            .as_ref()
            .unwrap();
        if annotation.role == SemanticRole::Heading
            || annotation.state.sort_key.is_some()
            || annotation.state.custom_sort_key.is_some()
            || annotation.state.effective_validation_result() != SemanticValidationResult::None
        {
            return true;
        }
        // A plain sliver boundary absorbs compatible Text, but that must
        // not prevent a different boundary from merging hint/value only.
        self.visible_semantic_children(element, entry)
            .iter()
            .any(|&child| self.has_compatible_label(child))
    }

    fn has_compatible_label(&self, element: ElementId) -> bool {
        let Some(entry) = self.elements.get(element.0) else {
            return false;
        };
        if !self.can_merge_text_fragment(element, entry, SemanticTextMerge::CompatibleLabels) {
            return false;
        }
        element_own_label(entry).is_some()
            || with_recursive_tree_stack(|| {
                self.visible_semantic_children(element, entry)
                    .iter()
                    .any(|&child| self.has_compatible_label(child))
            })
    }

    /// Forms a merge from simple annotation fragments at a box or sliver
    /// boundary. Count actions before suppression: two tap handlers
    /// conflict even if one is currently blocked from accessibility.
    fn compatible_action_fragments(
        &self,
        element: ElementId,
        entry: &Element,
    ) -> Option<Vec<(ElementId, u16)>> {
        let properties = entry.widget.semantic_properties();
        let explicit = properties.explicit.as_ref()?;
        if explicit.role != SemanticRole::GenericContainer
            || !explicit.state.container
            || explicit.state.explicit_child_nodes
            || properties.merge_descendants
            || !properties.callbacks.custom.is_empty()
            || !properties.callbacks.bound.is_empty()
            || explicit.actions.iter().any(|action| {
                !MERGEABLE_SEMANTIC_ACTIONS.contains(action)
                    || !properties.callbacks.supports(*action)
            })
        {
            return None;
        }
        let parent_viewport = entry.parent.filter(|parent| {
            self.elements.get(parent.0).is_some_and(|entry| {
                matches!(entry.widget.kind(), WidgetKind::SliverViewport { .. })
            })
        });
        let eligible = if let Some(viewport) = parent_viewport {
            self.viewport_sliver_child(viewport, element)
                .is_some_and(|(_, id)| crate::scrolling::is_semantics_anchor(id))
        } else {
            can_own_hint_value(entry, effective_focus_block(entry, false))
        };
        if !eligible {
            return None;
        }

        let own_actions = mergeable_callback_mask(&properties.callbacks);
        let mut work = self.visible_semantic_children(element, entry).into_owned();
        work.reverse();
        let mut fragments = Vec::new();
        let mut actions = own_actions;
        while let Some(child) = work.pop() {
            let source = self.elements.get(child.0)?;
            if !self.can_contribute_merged_semantics(source) {
                continue;
            }
            if source
                .widget
                .semantic_properties()
                .explicit
                .as_ref()
                .is_some_and(|node| node.state.container)
            {
                // This boundary still publishes its own node. It does not
                // veto merging compatible annotations alongside it.
                continue;
            }
            let mask = self.compatible_action_fragment_mask(child, source)?;
            if actions & mask != 0 {
                return None;
            }
            actions |= mask;
            if mask != 0 || element_own_label(source).is_some() {
                fragments.push((child, mask));
            }
            work.extend(
                self.visible_semantic_children(child, source)
                    .iter()
                    .rev()
                    .copied(),
            );
        }
        (actions != own_actions).then_some(fragments)
    }

    fn compatible_action_fragment_mask(&self, element: ElementId, entry: &Element) -> Option<u16> {
        let properties = entry.widget.semantic_properties();
        if !self.can_contribute_merged_semantics(entry)
            || properties.merge_descendants
            || properties.paragraph_parts.is_some()
            || properties.tag_for_children.is_some()
            || properties.locale_for_subtree.is_some()
            || properties.description.is_some()
            || !properties.callbacks.custom.is_empty()
            || !properties.callbacks.bound.is_empty()
            || matches!(entry.widget.kind(), WidgetKind::IndexedSemantics { .. })
        {
            return None;
        }
        let Some(explicit) = properties.explicit.as_deref() else {
            let kind = entry.widget.kind();
            if is_label_gesture_detector(kind)
                && super::focus::annotated_focus_node(kind).is_none()
                && let Some(mask) = self.gesture_action_mask(element, entry)
            {
                // A raw gesture's action is compatible with a plain
                // ancestor label. Equal actions still conflict above.
                return Some(mask);
            }
            return (!self.focus_semantics_boundary(element, entry)).then_some(0);
        };
        if explicit.role != SemanticRole::GenericContainer
            || (explicit.label.is_none() && explicit.actions.is_empty())
            || explicit.value.is_some()
            || explicit.description.is_some()
            || explicit.actions.iter().any(|action| {
                !MERGEABLE_SEMANTIC_ACTIONS.contains(action)
                    || !properties.callbacks.supports(*action)
            })
            || explicit.state
                != (SemanticState {
                    text_direction: explicit.state.text_direction,
                    text_attributes: explicit.state.text_attributes.clone(),
                    ..SemanticState::default()
                })
            || matches!(
                entry.widget.kind(),
                WidgetKind::Button(_)
                    | WidgetKind::Image { .. }
                    | WidgetKind::Gesture { .. }
                    | WidgetKind::RawInput { .. }
                    | WidgetKind::TextField(_)
                    | WidgetKind::SelectableText { .. }
                    | WidgetKind::Scroll { .. }
                    | WidgetKind::ListWheelScrollView { .. }
                    | WidgetKind::SliverViewport { .. }
                    | WidgetKind::Table { .. }
            )
        {
            return None;
        }
        Some(mergeable_callback_mask(&properties.callbacks))
    }

    fn merged_compatible_action_source(
        &self,
        element: ElementId,
        action: SemanticActionKind,
    ) -> Option<ElementId> {
        let bit = MERGEABLE_SEMANTIC_ACTIONS
            .iter()
            .position(|&candidate| candidate == action)?;
        let entry = self.elements.get(element.0)?;
        self.compatible_action_fragments(element, entry)?
            .into_iter()
            .find_map(|(child, mask)| {
                (mask & (1 << bit) != 0 && !self.pointer_actions_blocked(child)).then_some(child)
            })
    }

    /// Resolve the current mounted callback rather than caching its pointer
    /// in the projected node. Handler-only replacements remain graph no-ops.
    pub(super) fn merged_compatible_action_callback(
        &self,
        element: ElementId,
        action: SemanticActionKind,
    ) -> Option<Rc<dyn Fn() + 'static>> {
        let child = self.merged_compatible_action_source(element, action)?;
        let entry = self.elements.get(child.0)?;
        entry
            .widget
            .semantic_properties()
            .callbacks
            .callback(action)
            .or_else(|| self.gesture_semantic_callback(child, entry, action))
    }

    fn can_merge_text_fragment(
        &self,
        element: ElementId,
        entry: &Element,
        policy: SemanticTextMerge,
    ) -> bool {
        if self.child_configuration_routes.sibling(element)
            || self.child_configuration_routes.omitted(element)
        {
            return false;
        }
        let routed_up = self.child_configuration_routes.merges_up(element);
        if policy == SemanticTextMerge::CompatibleActions {
            return self
                .compatible_action_fragment_mask(element, entry)
                .is_some();
        }
        if matches!(
            policy,
            SemanticTextMerge::HintAndValue {
                merge_labels: true,
                ..
            }
        ) && self.can_merge_text_fragment(element, entry, SemanticTextMerge::CompatibleLabels)
        {
            return true;
        }
        if let SemanticTextMerge::GestureLabel { gesture, label } = policy {
            return element == gesture
                || element == label
                || (self.can_contribute_merged_semantics(entry)
                    && !self.focus_semantics_boundary(element, entry));
        }
        // A controls-only merge does not absorb labels or their roles.
        if policy == SemanticTextMerge::CompatibleControls && element_own_label(entry).is_some() {
            return false;
        }
        let properties = entry.widget.semantic_properties();
        if (properties.merge_inline_paragraph && policy != SemanticTextMerge::CompatibleLabels)
            || !self.can_contribute_merged_semantics(entry)
            || properties.merge_descendants
            || (!routed_up && properties.tag_for_children.is_some())
            || properties.locale_for_subtree.is_some()
            || properties.description.is_some()
            || !properties.callbacks.is_none()
            || matches!(entry.widget.kind(), WidgetKind::IndexedSemantics { .. })
        {
            return false;
        }
        let kind = entry.widget.kind();
        if policy == SemanticTextMerge::CompatibleChoices {
            if matches!(
                kind,
                WidgetKind::Button(_)
                    | WidgetKind::Image { .. }
                    | WidgetKind::Gesture { .. }
                    | WidgetKind::RawInput { .. }
                    | WidgetKind::TextField(_)
                    | WidgetKind::SelectableText { .. }
                    | WidgetKind::Scroll { .. }
                    | WidgetKind::ListWheelScrollView { .. }
                    | WidgetKind::SliverViewport { .. }
                    | WidgetKind::Table { .. }
            ) {
                return false;
            }
            if let Some(explicit) = &properties.explicit {
                let state = &explicit.state;
                return explicit.role == SemanticRole::GenericContainer
                    && explicit.actions.is_empty()
                    && explicit.value.is_none()
                    && explicit.description.is_none()
                    && state.text_attributes.as_ref().is_none_or(|attributes| {
                        attributes.hint.is_empty() && attributes.value.is_empty()
                    })
                    && *state
                        == SemanticState {
                            text_direction: state.text_direction,
                            text_attributes: state.text_attributes.clone(),
                            checked: state.checked,
                            selected: state.selected,
                            has_selected_state: state.has_selected_state,
                            expanded: state.expanded,
                            toggled: state.toggled,
                            required: state.required,
                            has_required_state: state.has_required_state,
                            enabled: state.enabled,
                            has_enabled_state: state.has_enabled_state,
                            ..SemanticState::default()
                        };
            }
            return !self.focus_semantics_boundary(element, entry);
        }
        match properties.explicit.as_deref() {
            Some(explicit) => {
                if policy == SemanticTextMerge::NestedLabelAndHint {
                    return is_simple_semantic_text_fragment(entry, routed_up);
                }
                // Incompatible annotations keep their independent node.
                let state = &explicit.state;
                if policy == SemanticTextMerge::CompatibleNativeHeader {
                    return explicit.role == SemanticRole::GenericContainer
                        && element_own_label(entry).is_none()
                        && explicit.value.is_none()
                        && explicit.description.is_none()
                        && explicit.actions.is_empty()
                        && bare_header_state(state)
                        && !matches!(
                            kind,
                            WidgetKind::Button(_)
                                | WidgetKind::Image { .. }
                                | WidgetKind::Gesture { .. }
                                | WidgetKind::RawInput { .. }
                                | WidgetKind::TextField(_)
                                | WidgetKind::SelectableText { .. }
                                | WidgetKind::Scroll { .. }
                                | WidgetKind::ListWheelScrollView { .. }
                                | WidgetKind::SliverViewport { .. }
                                | WidgetKind::Table { .. }
                        );
                }
                if policy == SemanticTextMerge::CompatibleControls {
                    return explicit.role == SemanticRole::GenericContainer
                        && explicit.label.is_none()
                        && explicit.value.is_none()
                        && explicit.description.is_none()
                        && explicit.actions.is_empty()
                        && state.controls_nodes.is_some()
                        && *state
                            == (SemanticState {
                                controls_nodes: state.controls_nodes.clone(),
                                ..SemanticState::default()
                            })
                        && !matches!(
                            kind,
                            WidgetKind::Button(_)
                                | WidgetKind::TextField(_)
                                | WidgetKind::Gesture { .. }
                                | WidgetKind::RawInput { .. }
                                | WidgetKind::Image { .. }
                                | WidgetKind::Scroll { .. }
                                | WidgetKind::ListWheelScrollView { .. }
                                | WidgetKind::SliverViewport { .. }
                                | WidgetKind::Table { .. }
                        );
                }
                let merges_validation = policy == SemanticTextMerge::CompatibleLabels;
                let validation = state.effective_validation_result();
                let text_is_compatible = match policy {
                    SemanticTextMerge::None
                    | SemanticTextMerge::CompatibleChoices
                    | SemanticTextMerge::NestedLabelAndHint
                    | SemanticTextMerge::CompatibleActions
                    | SemanticTextMerge::GestureLabel { .. }
                    | SemanticTextMerge::CompatibleNativeHeader
                    | SemanticTextMerge::CompatibleControls => false,
                    SemanticTextMerge::CompatibleLabels => {
                        (explicit.label.is_some() || validation != SemanticValidationResult::None)
                            && explicit.value.is_none()
                            && explicit.description.is_none()
                            && state.text_attributes.as_ref().is_none_or(|attributes| {
                                attributes.hint.is_empty() && attributes.value.is_empty()
                            })
                    }
                    SemanticTextMerge::HintAndValue { take_value, .. } => {
                        let has_value = explicit
                            .value
                            .as_deref()
                            .is_some_and(|value| !value.is_empty());
                        explicit.label.is_none()
                            && (explicit.description.is_some() || explicit.value.is_some())
                            && (take_value || !has_value)
                            && !state.accessibility_focus_block_type.blocks_focus()
                            && state
                                .text_attributes
                                .as_ref()
                                .is_none_or(|attributes| attributes.label.is_empty())
                    }
                };
                text_is_compatible
                    && explicit.role == SemanticRole::GenericContainer
                    && explicit.actions.is_empty()
                    && !matches!(
                        kind,
                        WidgetKind::Button(_)
                            | WidgetKind::Image { .. }
                            | WidgetKind::Gesture { .. }
                            | WidgetKind::RawInput { .. }
                            | WidgetKind::TextField(_)
                            | WidgetKind::SelectableText { .. }
                            | WidgetKind::Scroll { .. }
                            | WidgetKind::ListWheelScrollView { .. }
                            | WidgetKind::SliverViewport { .. }
                            | WidgetKind::Table { .. }
                    )
                    && *state
                        == SemanticState {
                            text_direction: state.text_direction,
                            text_attributes: state.text_attributes.clone(),
                            accessibility_focus_block_type: state.accessibility_focus_block_type,
                            invalid: merges_validation && state.invalid,
                            validation_result: if merges_validation {
                                state.validation_result
                            } else {
                                SemanticValidationResult::None
                            },
                            ..SemanticState::default()
                        }
            }
            None => {
                // Only text goes up by these policies, which would lose the
                // action. The node itself can still go into its parent's.
                if is_label_gesture_detector(kind)
                    && self.gesture_actions(element, entry, kind).next().is_some()
                {
                    return false;
                }
                !self.focus_semantics_boundary(element, entry)
                    // A native header owner merges only the header flag,
                    // so a labelled descendant keeps its own node.
                    && (!matches!(
                        policy,
                        SemanticTextMerge::HintAndValue { .. }
                            | SemanticTextMerge::NestedLabelAndHint
                            | SemanticTextMerge::CompatibleNativeHeader
                    ) || element_own_label(entry).is_none()
                        || (policy == SemanticTextMerge::NestedLabelAndHint
                            && matches!(kind, WidgetKind::Text { .. })))
            }
        }
    }

    fn has_compatible_native_header(&self, element: ElementId) -> bool {
        let Some(entry) = self.elements.get(element.0) else {
            return false;
        };
        if !self.can_merge_text_fragment(element, entry, SemanticTextMerge::CompatibleNativeHeader)
        {
            return false;
        }
        if entry.widget.semantic_properties().explicit.is_some() {
            return true;
        }
        with_recursive_tree_stack(|| {
            self.visible_semantic_children(element, entry)
                .iter()
                .any(|&child| self.has_compatible_native_header(child))
        })
    }

    fn push_nested_semantic_text(
        &self,
        element: ElementId,
        labels: &mut MergedSemanticSummary,
        hints: &mut MergedNestedHints,
    ) {
        let Some(entry) = self.elements.get(element.0) else {
            return;
        };
        if !self.can_merge_text_fragment(element, entry, SemanticTextMerge::NestedLabelAndHint) {
            return;
        }
        if let Some((merge_up, _, _)) = self.child_configuration_routes.delegate(element) {
            for &child in merge_up {
                self.push_nested_semantic_text(child, labels, hints);
            }
            return;
        }
        if self.child_configuration_routes.merges_up(element) {
            take_routed_semantic_value(entry, labels);
        }
        let direction = self.semantic_label_direction(element, entry);
        if let Some(label) = element_own_label(entry) {
            labels.add_label(&label, direction, element_label_attributes(entry));
        }
        if let Some(explicit) = &entry.widget.semantic_properties().explicit
            && let Some(hint) = &explicit.description
        {
            append_semantic_text(
                &mut hints.text,
                &mut hints.attributes,
                &mut hints.direction,
                hint,
                direction,
                explicit
                    .state
                    .text_attributes
                    .as_ref()
                    .map_or(&[], |attrs| attrs.hint.as_slice()),
            );
        }
        with_recursive_tree_stack(|| {
            for &child in self.visible_semantic_children(element, entry).iter() {
                self.push_nested_semantic_text(child, labels, hints);
            }
        });
    }

    fn has_compatible_choices(&self, element: ElementId, entry: &Element) -> bool {
        let mut occupied = 0;
        self.visible_semantic_children(element, entry)
            .iter()
            .all(|&child| self.scan_compatible_choices(child, &mut occupied))
            && occupied != 0
    }

    fn scan_compatible_choices(&self, element: ElementId, occupied: &mut u8) -> bool {
        let Some(entry) = self.elements.get(element.0) else {
            return true;
        };
        if !self.can_merge_text_fragment(element, entry, SemanticTextMerge::CompatibleChoices) {
            return true;
        }
        if let Some(explicit) = &entry.widget.semantic_properties().explicit {
            let mask = choice_state_mask(&explicit.state);
            if *occupied & mask != 0 {
                // Flutter treats two declarations of the same choice
                // state as a conflict even when both values are equal.
                return false;
            }
            *occupied |= mask;
        }
        with_recursive_tree_stack(|| {
            self.visible_semantic_children(element, entry)
                .iter()
                .all(|&child| self.scan_compatible_choices(child, occupied))
        })
    }

    fn push_compatible_choices(&self, element: ElementId, merged: &mut MergedSemanticSummary) {
        let Some(entry) = self.elements.get(element.0) else {
            return;
        };
        if !self.can_merge_text_fragment(element, entry, SemanticTextMerge::CompatibleChoices) {
            return;
        }
        if let Some(explicit) = &entry.widget.semantic_properties().explicit {
            merged.add_choice_state(&explicit.state);
            merged.enabled = merge_tristate(merged.enabled, explicit.state.enabled_state());
        }
        if let Some(label) = element_own_label(entry) {
            merged.add_label(
                &label,
                self.semantic_label_direction(element, entry),
                element_label_attributes(entry),
            );
        }
        with_recursive_tree_stack(|| {
            for &child in self.visible_semantic_children(element, entry).iter() {
                self.push_compatible_choices(child, merged);
            }
        });
    }

    fn push_compatible_labels(&self, element: ElementId, merged: &mut MergedSemanticSummary) {
        let Some(entry) = self.elements.get(element.0) else {
            return;
        };
        if !self.can_merge_text_fragment(element, entry, SemanticTextMerge::CompatibleLabels) {
            return;
        }
        if entry.widget.semantic_properties().merge_inline_paragraph {
            with_recursive_tree_stack(|| {
                self.push_ordered_inline_paragraph_labels(
                    element,
                    merged,
                    Self::push_compatible_labels,
                );
            });
            return;
        }
        if let Some(explicit) = &entry.widget.semantic_properties().explicit {
            merged.validation = merged
                .validation
                .merge(explicit.state.effective_validation_result());
        }
        if let Some(label) = element_own_label(entry) {
            merged.add_label(
                &label,
                self.semantic_label_direction(element, entry),
                element_label_attributes(entry),
            );
        }
        with_recursive_tree_stack(|| {
            for &child in self.visible_semantic_children(element, entry).iter() {
                self.push_compatible_labels(child, merged);
            }
        });
    }

    fn push_compatible_controls(&self, element: ElementId, controls: &mut Option<Arc<[String]>>) {
        let Some(entry) = self.elements.get(element.0) else {
            return;
        };
        if !self.can_merge_text_fragment(element, entry, SemanticTextMerge::CompatibleControls) {
            return;
        }
        if let Some(own) = entry
            .widget
            .semantic_properties()
            .explicit
            .as_ref()
            .and_then(|explicit| explicit.state.controls_nodes.as_ref())
        {
            SemanticState::absorb_controls_nodes(controls, own);
        }
        with_recursive_tree_stack(|| {
            for &child in self.visible_semantic_children(element, entry).iter() {
                self.push_compatible_controls(child, controls);
            }
        });
    }

    fn count_compatible_values(&self, element: ElementId, entry: &Element) -> u8 {
        let mut count = 0;
        for &child in self.visible_semantic_children(element, entry).iter() {
            let Some(entry) = self.elements.get(child.0) else {
                continue;
            };
            if !self.can_merge_text_fragment(
                child,
                entry,
                SemanticTextMerge::HintAndValue {
                    take_value: true,
                    merge_labels: false,
                },
            ) {
                continue;
            }
            if entry
                .widget
                .semantic_properties()
                .explicit
                .as_ref()
                .and_then(|data| data.value.as_deref())
                .is_some_and(|value| !value.is_empty())
            {
                count += 1;
            }
            if count < 2 {
                count += with_recursive_tree_stack(|| self.count_compatible_values(child, entry));
            }
            // Two or more usable values conflict. No need to count farther.
            if count >= 2 {
                return 2;
            }
        }
        count
    }

    fn push_compatible_hint_value(
        &self,
        element: ElementId,
        policy: SemanticTextMerge,
        fields: &mut MergedSemanticFields,
    ) {
        let Some(entry) = self.elements.get(element.0) else {
            return;
        };
        if !self.can_merge_text_fragment(element, entry, policy) {
            return;
        }
        if let Some(explicit) = &entry.widget.semantic_properties().explicit {
            let direction = self.semantic_label_direction(element, entry);
            if fields.direction.is_none() {
                fields.direction = direction;
            }
            let attributes = explicit.state.text_attributes.as_deref();
            if let Some(hint) = &explicit.description {
                append_semantic_text(
                    &mut fields.hint,
                    &mut fields.hint_attributes,
                    &mut fields.direction,
                    hint,
                    direction,
                    attributes.map_or(&[], |attributes| attributes.hint.as_slice()),
                );
            }
            if let Some(value) = explicit.value.as_ref().filter(|value| !value.is_empty()) {
                fields.value = Some(value.clone());
                if let Some(attributes) = attributes {
                    fields.value_attributes.clone_from(&attributes.value);
                }
            }
        }
        with_recursive_tree_stack(|| {
            for &child in self.visible_semantic_children(element, entry).iter() {
                self.push_compatible_hint_value(child, policy, fields);
            }
        });
    }

    fn append_child_configuration_text(
        &self,
        members: &[ElementId],
        merged: &mut MergedSemanticSummary,
    ) {
        for &id in members {
            let entry = self.element_live(id, "selected child semantics configuration");
            take_routed_semantic_value(entry, merged);
            if let Some(label) = element_own_label(entry) {
                merged.add_label(
                    &label,
                    self.semantic_label_direction(id, entry),
                    element_label_attributes(entry),
                );
            }
        }
    }

    fn append_configured_merged_children(
        &self,
        element: ElementId,
        merged: &mut MergedSemanticSummary,
    ) -> bool {
        let Some((merge_up, siblings, independent)) =
            self.child_configuration_routes.delegate(element)
        else {
            return false;
        };
        self.append_child_configuration_text(merge_up, merged);
        for &anchor in siblings {
            if let Some(group) = self.child_configuration_routes.group(anchor) {
                self.append_child_configuration_text(group, merged);
            }
        }
        for &child in independent {
            self.push_merged_semantics(child, merged);
        }
        true
    }

    fn editor_semantics(
        &self,
        element: ElementId,
        entry: &Element,
        render: &RenderNode,
        spec: &super::specs::TextFieldSpec,
    ) -> (SemanticRole, String, SemanticState, Vec<SemanticActionKind>) {
        let render_id = entry.render;
        let value = spec.controller.value();
        let spoken = self
            .editable_span_semantics(render_id)
            .and_then(|semantics| semantics.spoken.as_ref());
        let focused = self.text_field_state_live(render_id).focused;
        let selection = (spec.enabled && spec.keyboard_selection_enabled)
            .then(|| spec.controller.selection_if_set())
            .flatten();
        let mut actions = actions_with_room(&[]);
        if focused && spec.enabled && spec.keyboard_selection_enabled {
            actions.push(SemanticActionKind::SetSelection);
        }
        if let Some(selection) = selection {
            if selection.extent > 0 {
                actions.push(SemanticActionKind::MoveCursorBackwardByCharacter);
                actions.push(SemanticActionKind::MoveCursorBackwardByWord);
            }
            if selection.extent < value.text.len() {
                actions.push(SemanticActionKind::MoveCursorForwardByCharacter);
                actions.push(SemanticActionKind::MoveCursorForwardByWord);
            }
        }
        // Flutter advertises setText only on the focused, editable field.
        if spec.enabled && !spec.read_only && focused {
            actions.push(SemanticActionKind::SetText);
        }
        // The selection controls own clipboard affordances even when
        // their toolbar is closed. A bare editor has no such controls.
        if focused
            && !spec.obscure_text
            && selection.is_some_and(|s| !s.is_collapsed())
            && let Some(options) = editor_semantic_clipboard_options(spec)
        {
            if options.copy {
                actions.push(SemanticActionKind::Copy);
            }
            if options.cut && !spec.read_only {
                actions.push(SemanticActionKind::Cut);
            }
        }
        if focused && selection.is_some() && self.semantic_pasteable_editor == Some(element) {
            actions.push(SemanticActionKind::Paste);
        }
        (
            if spec.multiline {
                SemanticRole::TextArea
            } else {
                SemanticRole::TextField
            },
            if spec.obscure_text {
                super::text::with_text_field_display(
                    &spec.controller,
                    "",
                    Some(spec.obscuring_character),
                    str::to_owned,
                )
            } else {
                spoken.map_or(value.text, |spoken| spoken.as_str().to_owned())
            },
            SemanticState {
                enabled: spec.enabled,
                text_attributes: spoken.filter(|spoken| !spoken.attributes().is_empty()).map(
                    |spoken| {
                        Arc::new(incular_semantics::SemanticTextAttributes {
                            value: spoken.attributes().to_vec(),
                            ..Default::default()
                        })
                    },
                ),
                focused,
                focusable: spec.enabled,
                editable: spec.enabled && !spec.read_only,
                input_type: match self.editable_input_type(entry, spec) {
                    incular_platform::TextInputType::Phone => SemanticsInputType::Phone,
                    incular_platform::TextInputType::Email => SemanticsInputType::Email,
                    incular_platform::TextInputType::Url => SemanticsInputType::Url,
                    _ => SemanticsInputType::Text,
                },
                multiline: spec.multiline,
                obscured: spec.obscure_text,
                read_only: spec.read_only,
                text_direction: match render.object.kind() {
                    RenderKind::TextField(field) => Some(field.text_direction),
                    _ => None,
                },
                selection: selection.map(|selection| SemanticTextSelection {
                    base: selection.base,
                    extent: selection.extent,
                }),
                ..SemanticState::default()
            },
            actions,
        )
    }

    fn push_merged_semantics(&self, element: ElementId, merged: &mut MergedSemanticSummary) {
        let Some(entry) = self.elements.get(element.0) else {
            return;
        };
        if !self.can_contribute_merged_semantics(entry) {
            return;
        }
        if self.child_configuration_routes.omitted(element) {
            return;
        }
        if entry.widget.semantic_properties().merge_inline_paragraph {
            // Inline paragraph fragments contribute labels, not an editor
            // target. The dispatch walk also skips this fragment subtree.
            let editor = std::mem::take(&mut merged.text_editor);
            with_recursive_tree_stack(|| {
                self.push_ordered_inline_paragraph_labels(
                    element,
                    merged,
                    Self::push_merged_semantics,
                );
            });
            merged.text_editor = editor;
            return;
        }
        if self.is_merged_text_editor(entry) {
            merged.text_editor.add(element);
        }
        if let Some(label) = element_own_label(entry) {
            merged.add_label(
                &label,
                self.semantic_label_direction(element, entry),
                element_label_attributes(entry),
            );
        } else if merged.direction.is_none() {
            merged.direction = entry
                .widget
                .semantic_properties()
                .explicit
                .as_ref()
                .and_then(|node| node.state.text_direction);
        }
        let callbacks = &entry.widget.semantic_properties().callbacks;
        if !callbacks.custom.is_empty() || !callbacks.bound.is_empty() {
            let blocked = self.pointer_actions_blocked(element);
            if !blocked {
                merged.add_custom_actions(callbacks);
            }
            for (bit, kind) in MERGED_BOUND_ACTIONS.into_iter().enumerate() {
                // Focus notifications are platform lifecycle events, not
                // user actions such as activation or clipboard requests.
                if (!blocked || kind.is_accessibility_focus_notification())
                    && callbacks.supports(kind)
                {
                    merged.standard_actions |= 1 << (MERGEABLE_SEMANTIC_ACTIONS.len() + bit);
                }
            }
        }
        if let Some(node) = self.merged_keyboard_focus_node(element, entry) {
            merged.focusable = true;
            merged.focused |= node.has_primary_focus();
            let action =
                self.focus_semantic_actions_enabled && !self.pointer_actions_blocked(element);
            if matches!(entry.widget.kind(), WidgetKind::TextField(_)) {
                merged.implicit_focus |= action;
            } else {
                merged.keyboard_focus_action |= action;
            }
        }
        if let Some(explicit) = &entry.widget.semantic_properties().explicit {
            if explicit.role == SemanticRole::Slider {
                take_routed_semantic_value(entry, merged);
                merged
                    .slider_values
                    .get_or_insert_with(Box::default)
                    .absorb(&explicit.state);
                if !self.pointer_actions_blocked(element) {
                    for (bit, kind) in MERGEABLE_SEMANTIC_ACTIONS.into_iter().enumerate() {
                        if MERGED_SLIDER_ACTIONS.contains(&kind) && callbacks.supports(kind) {
                            merged.standard_actions |= 1 << bit;
                        }
                    }
                }
            }
            merged.add_choice_state(&explicit.state);
            if explicit
                .state
                .declared_input_focusable()
                .unwrap_or(explicit.state.focusable)
            {
                merged.focusable = true;
                merged.focused |= explicit
                    .state
                    .declared_focused
                    .unwrap_or(explicit.state.focused);
            }
            merged.validation = merged
                .validation
                .merge(explicit.state.effective_validation_result());
            merged.annotation_flags = merged
                .annotation_flags
                .merge(explicit.state.annotation_flags);
            if merged.input_type == SemanticsInputType::None {
                merged.input_type = explicit.state.input_type;
            }
            if let Some(controls) = &explicit.state.controls_nodes {
                SemanticState::absorb_controls_nodes(&mut merged.controls_nodes, controls);
            }
            merged.add_tags(&explicit.state.tags);
            if merged.hit_test == SemanticsHitTestBehavior::Defer {
                merged.hit_test = explicit.state.hit_test_behavior;
            }
        }
        let enabled = entry
            .widget
            .semantic_properties()
            .explicit
            .as_ref()
            .and_then(|explicit| explicit.state.enabled_state())
            .or_else(|| match entry.widget.kind() {
                WidgetKind::Button(spec) => Some(spec.enabled),
                WidgetKind::TextField(spec) if !spec.enabled => Some(false),
                _ => None,
            });
        merged.enabled = merge_tristate(merged.enabled, enabled);
        merged.focus_block = merged.focus_block.merge(explicit_focus_block(entry));
        if merged.heading.is_none() {
            merged.heading = entry
                .widget
                .semantic_properties()
                .explicit
                .as_ref()
                .and_then(|properties| properties.state.heading_level);
        }
        if self.append_configured_merged_children(element, merged) {
            return;
        }
        for &child in self.visible_semantic_children(element, entry).iter() {
            self.push_merged_semantics(child, merged);
        }
    }

    pub(super) fn semantics_hidden(&self, entry: &Element) -> bool {
        semantics_hidden(self, entry)
            || self
                .renders
                .get(entry.render.0)
                .is_some_and(|render| render.parked)
    }

    fn can_contribute_merged_semantics(&self, entry: &Element) -> bool {
        !self.semantics_hidden(entry)
            && (!matches!(
                entry.widget.kind(),
                WidgetKind::CompositedTransformFollower { .. }
            ) || (self
                .render_world_transform(entry.render)
                .has_drawable_area()
                && self.follower_content_visible(entry.render)))
    }

    /// Flutter's merged focus flags come from focus nodes that actually
    /// participate in semantics, not from passive shortcut ancestors.
    fn merged_keyboard_focus_node<'a>(
        &self,
        element: ElementId,
        entry: &'a Element,
    ) -> Option<&'a incular_gestures::FocusNode> {
        super::focus::annotated_focus_node(entry.widget.kind()).filter(|_| {
            !explicit_focus_block(entry).blocks_focus() && self.can_request_focus(element)
        })
    }

    /// Resolves programmatic input focus through a MergeSemantics owner.
    /// An explicit callback on the owner is handled by the runtime first.
    #[doc(hidden)]
    #[must_use]
    pub fn semantic_focus_target(&self, element: ElementId) -> Option<ElementId> {
        if self.can_dispatch_semantic_focus(element) {
            return Some(element);
        }
        let entry = self.elements.get(element.0)?;
        if !self.focus_semantic_actions_enabled || !absorbs_descendant_semantics(entry) {
            return None;
        }
        self.visible_semantic_children(element, entry)
            .iter()
            .find_map(|&child| self.find_merged_semantic_focus_target(child))
    }

    fn find_merged_semantic_focus_target(&self, element: ElementId) -> Option<ElementId> {
        let entry = self.elements.get(element.0)?;
        if !self.can_contribute_merged_semantics(entry) || self.pointer_actions_blocked(element) {
            return None;
        }
        if self.merged_keyboard_focus_node(element, entry).is_some() {
            return Some(element);
        }
        with_recursive_tree_stack(|| {
            self.visible_semantic_children(element, entry)
                .iter()
                .find_map(|&child| self.find_merged_semantic_focus_target(child))
        })
    }

    /// Resolves activation to the first live handler in a merged subtree.
    /// An ordinary node may activate only itself. Excluded or pointer-
    /// blocked descendants cannot take the merged node's action.
    #[doc(hidden)]
    #[must_use]
    pub fn semantic_activation_target(&self, element: ElementId) -> Option<ElementId> {
        let entry = self.elements.get(element.0)?;
        self.find_semantic_activation_target(element, absorbs_descendant_semantics(entry))
            .or_else(|| self.focus_gesture_action_target(element, SemanticActionKind::Activate))
            .or_else(|| self.merged_compatible_action_source(element, SemanticActionKind::Activate))
    }

    fn find_semantic_activation_target(
        &self,
        element: ElementId,
        search_descendants: bool,
    ) -> Option<ElementId> {
        let entry = self.elements.get(element.0)?;
        if !self.can_contribute_merged_semantics(entry) || self.pointer_actions_blocked(element) {
            return None;
        }
        if semantic_action_is_executable(
            entry.widget.kind(),
            SemanticActionKind::Activate,
            &entry.widget.semantic_properties().callbacks,
        ) || self
            .raw_default_gesture_callbacks(element, entry, SemanticActionKind::Activate)
            .is_some()
        {
            return Some(element);
        }
        if !search_descendants {
            return None;
        }
        with_recursive_tree_stack(|| {
            self.visible_semantic_children(element, entry)
                .iter()
                .find_map(|&child| self.find_semantic_activation_target(child, true))
        })
    }

    pub(super) fn merged_bound_action_callback(
        &self,
        element: ElementId,
        action: SemanticActionKind,
    ) -> Option<crate::semantics::BoundSemanticCallback> {
        if !MERGED_BOUND_ACTIONS.contains(&action) {
            return None;
        }
        self.find_merged_callback(
            element,
            action.is_accessibility_focus_notification(),
            &mut |_, entry| {
                entry
                    .widget
                    .semantic_properties()
                    .callbacks
                    .bound_callback(action)
            },
        )
    }

    pub(super) fn merged_slider_action_callback(
        &self,
        element: ElementId,
        action: SemanticActionKind,
    ) -> Option<Rc<dyn Fn() + 'static>> {
        if !MERGED_SLIDER_ACTIONS.contains(&action) {
            return None;
        }
        self.find_merged_callback(element, false, &mut |_, entry| {
            let properties = entry.widget.semantic_properties();
            let explicit = properties.explicit.as_ref()?;
            (explicit.role == SemanticRole::Slider)
                .then(|| properties.callbacks.callback(action))
                .flatten()
        })
    }

    fn single_merged_text_editor(&self, element: ElementId) -> Option<ElementId> {
        let mut editor = MergedTextEditor::Absent;
        let _ = self.find_merged_callback(element, true, &mut |id, entry| {
            if self.is_merged_text_editor(entry) {
                editor.add(id);
            }
            matches!(editor, MergedTextEditor::Ambiguous).then_some(())
        });
        editor.unique()
    }

    fn is_merged_text_editor(&self, entry: &Element) -> bool {
        matches!(entry.widget.kind(), WidgetKind::TextField(spec)
            if spec.literal_spans.is_none() || !self.editable_has_semantic_fragments(entry.render))
    }

    pub(super) fn mark_merged_editor_semantics(&mut self, render: RenderObjectId) {
        let Some(mut parent) = self.element_for_render(render) else {
            return;
        };
        let mut owner = None;
        // A leaf's Node mark normally rewrites only its own published node.
        // An absorbed editor instead contributes to the outermost merge
        // owner, which has already consumed the previous pass's dirty bits.
        while let Some(ancestor) = self.elements.get(parent.0).and_then(|entry| entry.parent) {
            let Some(entry) = self.elements.get(ancestor.0) else {
                break;
            };
            if absorbs_descendant_semantics(entry) {
                owner = Some(entry.render);
            }
            parent = ancestor;
        }
        if let Some(owner) = owner.filter(|&owner| owner != render) {
            self.mark_render_semantics(owner, SemanticsDirty::Node);
        }
    }

    /// The live underlying editor of a merged semantic field. Revalidate
    /// visibility and the user-action mask before dispatch.
    #[doc(hidden)]
    pub fn merged_semantic_text_editor(
        &self,
        element: ElementId,
        action: SemanticActionKind,
    ) -> Option<ElementId> {
        if !merged_editor_action(action) {
            return None;
        }
        let node = self
            .semantics
            .node(self.semantic_node_for_element(element)?)?;
        if !matches!(node.role, SemanticRole::TextField | SemanticRole::TextArea)
            || !node.actions.contains(&action)
        {
            return None;
        }
        let editor = self.single_merged_text_editor(element)?;
        (!self.pointer_actions_blocked(editor)).then_some(editor)
    }

    /// Uses the same visible, independent descendants as the merged summary.
    /// Resolve the handler at dispatch time so callback-only rebuilds do not
    /// need a new semantic node or a platform tree update.
    fn find_merged_callback<T>(
        &self,
        element: ElementId,
        allow_blocked: bool,
        callback: &mut impl FnMut(ElementId, &Element) -> Option<T>,
    ) -> Option<T> {
        let entry = self.elements.get(element.0)?;
        if !absorbs_descendant_semantics(entry) {
            return None;
        }
        self.find_callback_in_merged_children(element, entry, allow_blocked, callback)
    }

    fn find_callback_in_merged_children<T>(
        &self,
        element: ElementId,
        entry: &Element,
        allow_blocked: bool,
        callback: &mut impl FnMut(ElementId, &Element) -> Option<T>,
    ) -> Option<T> {
        let children = match self.child_configuration_routes.delegate(element) {
            // Routed text fragments do not contribute to the action summary.
            Some((_, _, independent)) => Cow::Borrowed(independent),
            None => self.visible_semantic_children(element, entry),
        };
        with_recursive_tree_stack(|| {
            children.iter().find_map(|&child| {
                let entry = self.elements.get(child.0)?;
                let properties = entry.widget.semantic_properties();
                if !self.can_contribute_merged_semantics(entry)
                    || self.child_configuration_routes.omitted(child)
                    || properties.merge_inline_paragraph
                    || (!allow_blocked && self.pointer_actions_blocked(child))
                {
                    return None;
                }
                callback(child, entry).or_else(|| {
                    self.find_callback_in_merged_children(child, entry, allow_blocked, callback)
                })
            })
        })
    }

    /// Resolves an advertised custom action to the current owning widget.
    /// Only a merged node can borrow handlers from its visible descendants.
    #[doc(hidden)]
    #[must_use]
    pub fn custom_semantic_action_callback(
        &self,
        element: ElementId,
        action: CustomSemanticsActionId,
    ) -> Option<Rc<dyn Fn() + 'static>> {
        let node = self.semantic_node_for_element(element)?;
        if self
            .semantics
            .node(node)?
            .state
            .custom_actions
            .binary_search_by_key(&action.0, |id| id.0)
            .is_err()
        {
            return None;
        }
        let entry = self.elements.get(element.0)?;
        let action = CustomSemanticsAction::get_action(action)?;
        self.find_custom_semantic_action(element, &action, absorbs_descendant_semantics(entry))
    }

    fn find_custom_semantic_action(
        &self,
        element: ElementId,
        action: &CustomSemanticsAction,
        search_descendants: bool,
    ) -> Option<Rc<dyn Fn() + 'static>> {
        let entry = self.elements.get(element.0)?;
        if !self.can_contribute_merged_semantics(entry) || self.pointer_actions_blocked(element) {
            return None;
        }
        if let Some(callback) = entry
            .widget
            .semantic_properties()
            .callbacks
            .custom
            .iter()
            .filter(|binding| &binding.action == action)
            .find_map(|binding| binding.callback.as_ref())
        {
            return Some(callback.clone());
        }
        if search_descendants {
            for &child in self.visible_semantic_children(element, entry).iter() {
                if let Some(callback) = self.find_custom_semantic_action(child, action, true) {
                    return Some(callback);
                }
            }
        }
        None
    }

    fn remember_semantic_point_order(
        &mut self,
        parent: Option<SemanticNodeId>,
        traversal_edges: &[(u32, u32, ElementId)],
    ) {
        if !traversal_edges.windows(2).any(|pair| pair[0].1 > pair[1].1) {
            if !self.semantic_point_order.is_empty() {
                self.semantic_point_order.remove(&parent);
            }
            return;
        }
        let published = match parent {
            Some(id) => self
                .semantics
                .node(id)
                .map_or(&[][..], |node| node.children.as_slice()),
            None => self.semantics.roots(),
        };
        // Viewports, tables and rich paragraphs can replace collected
        // children with synthetic ranges or groups. Never bypass one to use a flat permutation.
        if published.len() != traversal_edges.len()
            || published
                .iter()
                .zip(traversal_edges)
                .any(|(node, edge)| self.semantic_ids.get(&edge.2) != Some(node))
        {
            self.semantic_point_order.remove(&parent);
            return;
        }
        let order = self.semantic_point_order.entry(parent).or_default();
        order.clear();
        order.extend(
            traversal_edges
                .iter()
                .zip(published)
                .map(|(edge, &node)| (edge.1, node)),
        );
        order.sort_unstable_by_key(|&(sequence, _)| sequence);
    }

    /// The child order used by semantic point dispatch, before reversing it
    /// to test the topmost child first.
    #[doc(hidden)]
    #[must_use]
    pub fn semantic_inverse_hit_test_children(
        &self,
        parent: SemanticNodeId,
    ) -> Option<Vec<SemanticNodeId>> {
        let node = self.semantics.node(parent)?;
        Some(self.semantic_point_order.get(&Some(parent)).map_or_else(
            || node.children.clone(),
            |order| order.iter().map(|&(_, child)| child).collect(),
        ))
    }

    /// The physical point-dispatch order of children under the implicit
    /// semantic root, independently of named traversal grafting.
    #[doc(hidden)]
    #[must_use]
    pub fn semantic_inverse_hit_test_roots(&self) -> Vec<SemanticNodeId> {
        self.semantic_point_order.get(&None).map_or_else(
            || self.semantics.roots().to_vec(),
            |order| order.iter().map(|&(_, child)| child).collect(),
        )
    }

    /// Selects a retained semantic action target at a logical window point.
    #[doc(hidden)]
    #[must_use]
    pub fn semantic_action_target_at(
        &self,
        position: Offset,
        action: &SemanticAction,
    ) -> Option<SemanticNodeId> {
        let kind = action.kind();
        self.semantic_node_in_children(
            None,
            self.semantics.roots(),
            position,
            &|semantic, element| {
                let Some(element) = element else {
                    return self.semantic_paragraph_gesture(semantic.id, kind).is_some();
                };
                semantic.supports_action(kind)
                    && match action {
                        SemanticAction::Custom(id) => {
                            self.custom_semantic_action_callback(element, *id).is_some()
                        }
                        _ => true,
                    }
            },
        )
    }

    /// The topmost semantic node at a logical window point that `accept`
    /// takes. A screen reader finds the node under an exploring finger so.
    #[must_use]
    pub fn semantic_node_at(
        &self,
        position: Offset,
        accept: impl Fn(&SemanticNode) -> bool,
    ) -> Option<SemanticNodeId> {
        self.semantic_node_in_children(None, self.semantics.roots(), position, &|semantic, _| {
            accept(semantic)
        })
    }

    fn semantic_node_in_children(
        &self,
        parent: Option<SemanticNodeId>,
        children: &[SemanticNodeId],
        position: Offset,
        accept: &AcceptSemanticNode<'_>,
    ) -> Option<SemanticNodeId> {
        if let Some(paint_order) = self.semantic_point_order.get(&parent) {
            return paint_order
                .iter()
                .rev()
                .find_map(|&(_, child)| self.semantic_node_in_subtree(child, position, accept))
                .or_else(|| {
                    // Literal text spans have no render children in paint order.
                    children
                        .iter()
                        .rev()
                        .filter(|id| self.paragraph_semantic_targets.contains_key(id))
                        .find_map(|&child| self.semantic_node_in_subtree(child, position, accept))
                });
        }
        children
            .iter()
            .rev()
            .find_map(|&child| self.semantic_node_in_subtree(child, position, accept))
    }

    fn semantic_node_in_subtree(
        &self,
        node: SemanticNodeId,
        position: Offset,
        accept: &AcceptSemanticNode<'_>,
    ) -> Option<SemanticNodeId> {
        let semantic = self.semantics.node(node)?;
        // Test the world AABB before reconstructing the local coordinates.
        if !semantic.bounds.contains(position) {
            return self.semantic_portal_children_at(semantic, position, accept);
        }
        let Some(element) = self.element_for_semantic_node(node) else {
            // Synthetic nodes have no local render box; their published
            // bounds still clip their children.
            return self
                .semantic_node_in_children(Some(node), &semantic.children, position, accept)
                .or_else(|| {
                    (position.x < semantic.bounds.origin.x + semantic.bounds.size.width
                        && position.y < semantic.bounds.origin.y + semantic.bounds.size.height
                        && accept(semantic, None))
                    .then_some(node)
                });
        };
        let render_id = self.render_id(element)?;
        let render = self.renders.get(render_id.0)?;
        let local = if self.has_projective_paint_ancestor(render_id, true) {
            let point = self
                .projected_semantic_matrix(render_id)
                .unproject_xy_plane(incular_core::Point64::new(
                    f64::from(position.x),
                    f64::from(position.y),
                ))?;
            Offset::new(point.x as f32, point.y as f32)
        } else {
            let world = self.render_world_transform(render_id);
            let child_world = world.then(self.child_content_transform(render_id));
            self.semantic_bounds_transform(render_id, world, child_world)
                .inverse_transform_point(position)?
        };
        // Like Flutter's Rect.contains, a semantic box excludes its right
        // and bottom edges. The pointer path has separate edge semantics.
        let bounds = self.semantic_local_bounds(render_id, render.size);
        if !(local.x >= bounds.origin.x
            && local.x < bounds.origin.x + bounds.size.width
            && local.y >= bounds.origin.y
            && local.y < bounds.origin.y + bounds.size.height)
        {
            return self.semantic_portal_children_at(semantic, position, accept);
        }
        self.semantic_node_in_children(Some(node), &semantic.children, position, accept)
            .or_else(|| accept(semantic, Some(element)).then_some(node))
    }

    /// A popup is placed in the owning view and can lie outside the box of
    /// every node it is mounted below. Other children stay clipped.
    fn semantic_portal_children_at(
        &self,
        semantic: &SemanticNode,
        position: Offset,
        accept: &AcceptSemanticNode<'_>,
    ) -> Option<SemanticNodeId> {
        if self.tracked.transient_portals.is_empty() {
            return None;
        }
        let element = self.element_for_semantic_node(semantic.id)?;
        let has_popup = self
            .transient_portal_entries()
            .iter()
            .any(|&(_, _, _, _, _, popup)| {
                std::iter::successors(Some(popup), |id| {
                    self.elements.get(id.0).and_then(|entry| entry.parent)
                })
                .any(|id| id == element)
            });
        if !has_popup {
            return None;
        }
        self.semantic_node_in_children(Some(semantic.id), &semantic.children, position, accept)
    }

    fn fitted_children_have_no_semantic_geometry(&self, entry: &Element) -> bool {
        matches!(entry.widget.kind(), WidgetKind::FittedBox { .. })
            && !self.fitted_content_is_visible(entry.render)
    }

    /// Exact local rectangles and logical window bases for ordinary retained
    /// semantic nodes. Merged, synthetic, or projective nodes can have
    /// published geometry that is not one render's affine rectangle.
    #[doc(hidden)]
    pub fn semantic_inspector_geometry(
        &self,
    ) -> FastHashMap<SemanticNodeId, (Rect, CoreTransform)> {
        self.semantic_ids
            .iter()
            .filter_map(|(&element, &id)| {
                let node = self.semantics.node(id)?;
                let render = self.render_id(element)?;
                let size = self.renders.get(render.0)?.size;
                let mut paint = self.render_world_paint_matrix(render);
                if self.semantic_bounds_use_child_basis(render) {
                    paint = paint.multiply(self.child_content_paint_matrix(render));
                }
                let world = paint.affine_xy_plane()?;
                // Do not flatten an actual 3D matrix into a purportedly
                // exact Flutter transform, even if its XY projection is affine.
                if paint != incular_core::Matrix4::from_affine(world) {
                    return None;
                }
                let local = self.semantic_local_bounds(render, size);
                if world.inverse().is_none() || world.try_transform_rect_bbox(local)? != node.bounds
                {
                    return None;
                }
                Some((id, (local, world)))
            })
            .collect()
    }

    /// World-space bounds of the semantic node of `render_id`.
    fn semantic_bounds(
        &self,
        render_id: RenderObjectId,
        world: CoreTransform,
        child_world: CoreTransform,
        needs_projection: bool,
    ) -> Rect {
        let render = self.render_live(render_id, "semantic render must remain live");
        let local = self.semantic_local_bounds(render_id, render.size);
        if needs_projection {
            return super::layout::project_paint_matrix_rect(
                self.projected_semantic_matrix(render_id),
                local,
            );
        }
        project_semantic_rect(
            self.semantic_bounds_transform(render_id, world, child_world),
            local,
        )
    }

    fn projected_semantic_matrix(&self, render: RenderObjectId) -> incular_core::Matrix4 {
        let matrix = self.render_world_paint_matrix_with_wheel_projection(render, true);
        if self.semantic_bounds_use_child_basis(render) {
            matrix.multiply(self.child_content_paint_matrix(render))
        } else {
            matrix
        }
    }

    /// Insets operate in local coordinates before the retained world transform.
    /// An over-deflated axis is empty rather than an invalid Size.
    fn semantic_local_bounds(&self, render: RenderObjectId, size: Size) -> Rect {
        let unmodified = Rect::from_origin_size(Offset::ZERO, size);
        if self.semantic_bounds_insets.is_empty() {
            return unmodified;
        }
        let Some(insets) = self.semantic_bounds_insets.get(&render) else {
            return unmodified;
        };
        let finite = |value: f32| if value.is_finite() { value } else { 0. };
        let left = finite(insets.left);
        let top = finite(insets.top);
        let width = (size.width - finite(insets.right) - left).max(0.);
        let height = (size.height - finite(insets.bottom) - top).max(0.);
        let size = Size::maybe_new(width, height).unwrap_or(Size::ZERO);
        Rect::from_origin_size(Offset::new(left, top), size)
    }

    fn semantic_bounds_transform(
        &self,
        render_id: RenderObjectId,
        world: CoreTransform,
        child_world: CoreTransform,
    ) -> CoreTransform {
        if self.semantic_bounds_use_child_basis(render_id) {
            child_world
        } else {
            world
        }
    }

    fn semantic_bounds_use_child_basis(&self, render: RenderObjectId) -> bool {
        self.content_transform(render).is_some()
            || matches!(
                self.render_live(render, "semantic render must remain live")
                    .object
                    .kind(),
                RenderKind::Follower { .. }
            )
    }
}

fn sliver_semantics_cache_clip(
    axis: Axis,
    size: Size,
    cache_extent: crate::ScrollCacheExtent,
) -> Rect {
    let main = axis.main_extent(size);
    let extension = cache_extent.resolve(main);
    Rect::from_origin_size(
        axis.offset(-extension, 0.),
        axis.size(main + 2. * extension, axis.cross_extent(size)),
    )
}

fn project_semantic_rect(world: CoreTransform, rect: Rect) -> Rect {
    // Keep annotation/clip geometry safe even before paint rejects an
    // invalid or unrepresentable projection.
    world.try_transform_rect_bbox(rect).unwrap_or_default()
}

fn semantic_clip_overlaps(clip: Rect, bounds: Rect) -> bool {
    clip.size.width > 0. && clip.size.height > 0. && clip.intersects(bounds)
}

/// How much of a visited element's semantics to rebuild.
#[derive(Clone, Copy)]
struct VisitScope {
    /// The element's own node is rebuilt in full.
    content: bool,
    /// Every element below is rebuilt in full.
    subtree_content: bool,
    /// The element's own bounds may have changed.
    own_bounds: bool,
    /// Every bound below may have changed.
    bounds_below: bool,
    /// A retained child list may need new spatial traversal ordering.
    descendant_bounds: bool,
    /// The element itself was placed or transformed anew.
    moved: bool,
    /// Nothing below the element was marked.
    clean_below: bool,
}

/// Scroll actions for the current offset: forward only before the maximum,
/// backward only after the start (Flutter `ScrollPosition` semantics).
/// An action list with one spare slot for the `ShowOnScreen` action every
/// node inside a viewport gains, so it does not reallocate per node.
fn actions_with_room(actions: &[SemanticActionKind]) -> Vec<SemanticActionKind> {
    let mut list = Vec::with_capacity(actions.len() + 1);
    list.extend_from_slice(actions);
    list
}

fn semantic_scroll_state_and_actions(
    kind: &RenderKind,
) -> (SemanticState, Vec<SemanticActionKind>) {
    let (controller, axis, reverse, child_count, physics) = match kind {
        RenderKind::Scroll {
            controller,
            axis,
            reverse,
            physics,
            ..
        } => (controller, *axis, *reverse, None, *physics),
        RenderKind::SliverViewport { config } => (
            &config.controller,
            config.axis,
            config.reverse,
            config.semantic_child_count,
            config.physics,
        ),
        RenderKind::ListWheelScrollView { config } => {
            let (controller, _) = config.scroll_interaction();
            (
                controller,
                Axis::Vertical,
                false,
                None,
                controller.attached_physics(),
            )
        }
        _ => return (SemanticState::default(), Vec::new()),
    };
    semantic_scroll_position(controller, axis, reverse, child_count, physics)
}

fn semantic_scroll_position(
    controller: &ScrollController,
    axis: Axis,
    reverse: bool,
    child_count: Option<usize>,
    physics: ScrollPhysics,
) -> (SemanticState, Vec<SemanticActionKind>) {
    use incular_semantics::{SemanticScrollAxis, SemanticScrollMetrics};
    // The layout driver keeps a finite operational bound for addressing
    // lazy slots. The public metrics preserve an unknown trailing extent.
    let metrics = controller.metrics();
    let have_dimensions = controller.has_content_dimensions();
    let state = SemanticState {
        has_implicit_scrolling: physics.allows_implicit_scrolling(),
        scroll_metrics: have_dimensions.then(|| SemanticScrollMetrics {
            axis: match axis {
                Axis::Horizontal => SemanticScrollAxis::Horizontal,
                Axis::Vertical => SemanticScrollAxis::Vertical,
            },
            reverse,
            offset: f64::from(metrics.pixels),
            minimum: f64::from(metrics.min_scroll_extent),
            maximum: f64::from(metrics.max_scroll_extent),
            child_count,
            first_visible_index: None,
        }),
        ..SemanticState::default()
    };
    (
        state,
        scroll_edge_actions(metrics, axis, reverse, physics, have_dimensions),
    )
}

/// Flutter names its semantics actions for the swipe direction. A normal
/// downwards viewport advances when its contents move upwards, for example.
pub(super) fn semantic_scroll_directions(
    axis: Axis,
    reverse: bool,
) -> (SemanticActionKind, SemanticActionKind) {
    use SemanticActionKind::{ScrollDown, ScrollLeft, ScrollRight, ScrollUp};
    match (axis, reverse) {
        (Axis::Vertical, false) => (ScrollUp, ScrollDown),
        (Axis::Vertical, true) => (ScrollDown, ScrollUp),
        (Axis::Horizontal, false) => (ScrollLeft, ScrollRight),
        (Axis::Horizontal, true) => (ScrollRight, ScrollLeft),
    }
}

fn scroll_edge_actions(
    metrics: incular_scroll::ScrollMetrics,
    axis: Axis,
    reverse: bool,
    physics: ScrollPhysics,
    have_dimensions: bool,
) -> Vec<SemanticActionKind> {
    let offset = metrics.pixels;
    let (min, max) = (metrics.min_scroll_extent, metrics.max_scroll_extent);
    let mut actions = Vec::with_capacity(5);
    if have_dimensions && physics.allows_implicit_scrolling() && max > min {
        actions.push(SemanticActionKind::ScrollToOffset);
    }
    if physics.should_accept_user_offset(offset, min, max) {
        let (forward, backward) = semantic_scroll_directions(axis, reverse);
        if offset < max {
            actions.extend([forward, SemanticActionKind::ScrollForward]);
        }
        if offset > min {
            actions.extend([backward, SemanticActionKind::ScrollBackward]);
        }
    }
    actions
}

/// The label set on the widget itself. A builder's only tells what it is going
/// to say before it is built; what it builds says it.
fn annotated_label(entry: &Element) -> Option<&str> {
    let label = entry.widget.semantic_properties().label.as_deref();
    label.filter(|_| !matches!(entry.widget.kind(), WidgetKind::LayoutBuilder { .. }))
}

/// The label an element declares for itself, without its descendants.
/// Borrowed from the element except for a button's gathered text.
fn element_own_label(entry: &Element) -> Option<Cow<'_, str>> {
    let properties = entry.widget.semantic_properties();
    properties
        .explicit
        .as_ref()
        .and_then(|explicit| explicit.label.as_deref())
        .or_else(|| annotated_label(entry))
        .map(Cow::Borrowed)
        .or_else(|| match entry.widget.kind() {
            WidgetKind::Text { .. } if properties.paragraph_parts.is_some() => None,
            WidgetKind::Text { text, .. } | WidgetKind::SelectableText { text, .. } => {
                Some(Cow::Borrowed(text.as_str()))
            }
            WidgetKind::Button(_) => widget_text(&entry.widget).map(Cow::Owned),
            _ => None,
        })
}

fn element_label_attributes(entry: &Element) -> &[StringAttribute] {
    let properties = entry.widget.semantic_properties();
    let attributes = if let Some(explicit) = properties
        .explicit
        .as_ref()
        .filter(|explicit| explicit.label.is_some())
    {
        explicit.state.text_attributes.as_ref()
    } else if properties.label.is_none() {
        properties.implicit_text_attributes.as_ref()
    } else {
        None
    };
    attributes.map_or(&[], |attributes| attributes.label.as_slice())
}

struct DragSemanticPhases<'a> {
    down: &'a Option<Rc<dyn Fn(incular_gestures::DragDownDetails)>>,
    start: &'a Option<Rc<dyn Fn(DragStartDetails)>>,
    update: &'a Option<Rc<dyn Fn(DragUpdateDetails)>>,
    end: &'a Option<Rc<dyn Fn(DragEndDetails)>>,
    has_cancel: bool,
}

impl<'a> DragSemanticPhases<'a> {
    fn for_axis(callbacks: &'a GestureCallbacks, axis: Option<Axis>) -> Self {
        match axis {
            Some(Axis::Horizontal) => Self {
                down: &callbacks.on_horizontal_drag_down,
                start: &callbacks.on_horizontal_drag_start,
                update: &callbacks.on_horizontal_drag_update,
                end: &callbacks.on_horizontal_drag_end,
                has_cancel: callbacks.on_horizontal_drag_cancel.is_some(),
            },
            Some(Axis::Vertical) => Self {
                down: &callbacks.on_vertical_drag_down,
                start: &callbacks.on_vertical_drag_start,
                update: &callbacks.on_vertical_drag_update,
                end: &callbacks.on_vertical_drag_end,
                has_cancel: callbacks.on_vertical_drag_cancel.is_some(),
            },
            None => Self {
                down: &callbacks.on_pan_down,
                start: &callbacks.on_pan_start,
                update: &callbacks.on_pan_update,
                end: &callbacks.on_pan_end,
                has_cancel: callbacks.on_pan_cancel.is_some(),
            },
        }
    }

    fn has_recognizer(&self) -> bool {
        self.down.is_some()
            || self.start.is_some()
            || self.update.is_some()
            || self.end.is_some()
            || self.has_cancel
    }

    fn bind(
        &self,
        start: DragStartDetails,
        update: DragUpdateDetails,
        end: DragEndDetails,
    ) -> impl Fn() + 'static + use<> {
        let (on_down, on_start, on_update, on_end) = (
            self.down.clone(),
            self.start.clone(),
            self.update.clone(),
            self.end.clone(),
        );
        move || {
            if let Some(callback) = &on_down {
                callback(incular_gestures::DragDownDetails {
                    global_position: start.global_position,
                    local_position: start.local_position,
                });
            }
            if let Some(callback) = &on_start {
                callback(start);
            }
            if let Some(callback) = &on_update {
                callback(update);
            }
            if let Some(callback) = &on_end {
                callback(end);
            }
        }
    }
}

fn semantic_drag_axis(action: SemanticActionKind) -> Option<(Axis, f32)> {
    match action {
        SemanticActionKind::ScrollLeft => Some((Axis::Horizontal, -1.)),
        SemanticActionKind::ScrollRight => Some((Axis::Horizontal, 1.)),
        SemanticActionKind::ScrollUp => Some((Axis::Vertical, -1.)),
        SemanticActionKind::ScrollDown => Some((Axis::Vertical, 1.)),
        _ => None,
    }
}

fn gesture_supports(
    callbacks: &GestureCallbacks,
    policy: Option<GestureSemanticPolicy>,
    action: SemanticActionKind,
) -> bool {
    policy.unwrap_or_default().allows(action)
        && match action {
            SemanticActionKind::Activate => callbacks.on_tap.is_some(),
            SemanticActionKind::LongPress => callbacks.on_long_press.is_some(),
            _ => semantic_drag_axis(action).is_some_and(|(axis, _)| {
                DragSemanticPhases::for_axis(callbacks, Some(axis)).has_recognizer()
                    || DragSemanticPhases::for_axis(callbacks, None).has_recognizer()
            }),
        }
}

fn has_only_gesture_label_metadata(widget: &Widget) -> bool {
    let properties = widget.semantic_properties();
    let mut baseline = SemanticProperties::default();
    // A raw recognizer filter changes the available actions, not the
    // ownership of the implicit label attached to those actions.
    if matches!(
        widget.kind(),
        WidgetKind::RawInput { kind, .. }
            if matches!(kind.as_ref(), crate::raw_input::RawInputKind::RawGestureDetector { .. })
    ) {
        baseline.callbacks.gesture_policy = properties.callbacks.gesture_policy;
    }
    properties == &baseline
}

fn is_label_gesture_detector(kind: &WidgetKind) -> bool {
    match kind {
        WidgetKind::Gesture { .. } => true,
        WidgetKind::RawInput { kind, .. } => matches!(
            kind.as_ref(),
            crate::raw_input::RawInputKind::RawGestureDetector {
                exclude_from_semantics: false,
                ..
            }
        ),
        _ => false,
    }
}

fn gesture_semantic_callbacks(kind: &WidgetKind) -> Option<&GestureCallbacks> {
    match kind {
        WidgetKind::Gesture { callbacks, .. } => Some(callbacks),
        WidgetKind::RawInput { kind, .. } => match kind.as_ref() {
            crate::raw_input::RawInputKind::RawGestureDetector {
                semantics: Some(delegate),
                exclude_from_semantics: false,
                ..
            } => Some(&delegate.0),
            _ => None,
        },
        _ => None,
    }
}

fn gesture_can_execute(
    kind: &WidgetKind,
    policy: Option<GestureSemanticPolicy>,
    action: SemanticActionKind,
) -> bool {
    gesture_semantic_callbacks(kind)
        .is_some_and(|callbacks| gesture_supports(callbacks, policy, action))
}

/// Callbacks for one accessibility action, ordered as in Flutter's
/// default delegate: its own recognizer, then the independent pan.
#[derive(Default)]
struct RawGestureAction<'a> {
    directional: Option<&'a GestureCallbacks>,
    pan: Option<&'a GestureCallbacks>,
}

/// Looks up a semantic gesture against the live descriptor, even if a stale
/// accessibility projection is still showing a formerly available direction.
impl WidgetTree {
    /// The actions a gesture detector offers assistive technology.
    fn gesture_actions<'a>(
        &'a self,
        element: ElementId,
        entry: &'a Element,
        kind: &'a WidgetKind,
    ) -> impl Iterator<Item = SemanticActionKind> + 'a {
        let policy = entry.widget.semantic_properties().callbacks.gesture_policy;
        GestureSemanticPolicy::ACTIONS
            .into_iter()
            .filter(move |&action| {
                gesture_semantic_callbacks(kind)
                    .is_some_and(|cb| gesture_supports(cb, policy, action))
                    || self
                        .raw_default_gesture_callbacks(element, entry, action)
                        .is_some()
            })
    }

    fn raw_default_gesture_callbacks(
        &self,
        element: ElementId,
        entry: &Element,
        action: SemanticActionKind,
    ) -> Option<RawGestureAction<'_>> {
        use incular_gestures::{DragAxis, GestureRecognizerSemantics};
        let requested_axis = semantic_drag_axis(action).map(|(axis, _)| match axis {
            Axis::Horizontal => DragAxis::Horizontal,
            Axis::Vertical => DragAxis::Vertical,
        });
        if requested_axis.is_none()
            && !matches!(
                action,
                SemanticActionKind::Activate | SemanticActionKind::LongPress
            )
        {
            return None;
        }
        let WidgetKind::RawInput { kind, .. } = entry.widget.kind() else {
            return None;
        };
        let crate::raw_input::RawInputKind::RawGestureDetector {
            semantics: None,
            exclude_from_semantics: false,
            ..
        } = kind.as_ref()
        else {
            return None;
        };
        if entry
            .widget
            .semantic_properties()
            .callbacks
            .gesture_policy
            .is_some_and(|policy| !policy.allows(action))
        {
            return None;
        }
        let recognizers = self.input.raw_recognizers.get(&element)?;
        let mut bindings = RawGestureAction::default();
        for factory in self.active_gesture_factories(element)? {
            let Some(role) = recognizers
                .get(&factory.type_id())
                .and_then(|recognizer| recognizer.gesture_semantics())
            else {
                continue;
            };
            match role {
                GestureRecognizerSemantics::Tap(callbacks)
                    if action == SemanticActionKind::Activate =>
                {
                    bindings.directional = Some(callbacks);
                    break;
                }
                GestureRecognizerSemantics::LongPress(callbacks)
                    if action == SemanticActionKind::LongPress =>
                {
                    bindings.directional = Some(callbacks);
                    break;
                }
                GestureRecognizerSemantics::Drag(DragAxis::Pan, callbacks)
                    if requested_axis.is_some() =>
                {
                    bindings.pan.get_or_insert(callbacks);
                }
                GestureRecognizerSemantics::Drag(axis, callbacks)
                    if requested_axis == Some(axis) =>
                {
                    bindings.directional.get_or_insert(callbacks);
                }
                _ => {}
            }
        }
        (bindings.directional.is_some() || bindings.pan.is_some()).then_some(bindings)
    }

    fn raw_default_gesture_handler(
        &self,
        id: ElementId,
        entry: &Element,
        action: SemanticActionKind,
    ) -> Option<Rc<dyn Fn() + 'static>> {
        use incular_gestures::{
            LongPressDownDetails, LongPressEndDetails, LongPressStartDetails, TapDownDetails,
            TapUpDetails, Velocity,
        };
        let bindings = self.raw_default_gesture_callbacks(id, entry, action)?;
        if semantic_drag_axis(action).is_some() {
            return self.semantic_gesture_scroll_handler(
                entry,
                action,
                None,
                bindings.directional,
                bindings.pan,
            );
        }
        let callbacks = bindings.directional?;
        let size = self.renders.get(entry.render.0)?.size;
        let local = Offset::new(size.width / 2., size.height / 2.);
        let global = self
            .render_world_transform(entry.render)
            .transform_point(local);
        match action {
            SemanticActionKind::Activate => {
                let down = callbacks.on_tap_down.clone();
                let up = callbacks.on_tap_up.clone();
                let tap = callbacks.on_tap.clone();
                Some(Rc::new(move || {
                    if let Some(down) = &down {
                        down(TapDownDetails {
                            global_position: global,
                            local_position: local,
                            kind: incular_core::PointerDeviceKind::Unknown,
                        });
                    }
                    if let Some(up) = &up {
                        up(TapUpDetails {
                            global_position: global,
                            local_position: local,
                            kind: incular_core::PointerDeviceKind::Unknown,
                        });
                    }
                    if let Some(tap) = &tap {
                        tap();
                    }
                }))
            }
            SemanticActionKind::LongPress => {
                let down = callbacks.on_long_press_down.clone();
                let start = callbacks.on_long_press_start.clone();
                let hold = callbacks.on_long_press.clone();
                let end = callbacks.on_long_press_end.clone();
                let up = callbacks.on_long_press_up.clone();
                Some(Rc::new(move || {
                    if let Some(down) = &down {
                        down(LongPressDownDetails {
                            global_position: global,
                            local_position: local,
                            kind: None,
                        });
                    }
                    if let Some(start) = &start {
                        start(LongPressStartDetails {
                            global_position: global,
                            local_position: local,
                        });
                    }
                    if let Some(hold) = &hold {
                        hold();
                    }
                    if let Some(end) = &end {
                        end(LongPressEndDetails {
                            global_position: global,
                            local_position: local,
                            velocity: Velocity::ZERO,
                        });
                    }
                    if let Some(up) = &up {
                        up();
                    }
                }))
            }
            _ => None,
        }
    }

    pub(super) fn gesture_semantic_callback(
        &self,
        id: ElementId,
        element: &Element,
        action: SemanticActionKind,
    ) -> Option<Rc<dyn Fn() + 'static>> {
        let Some(callbacks) = gesture_semantic_callbacks(element.widget.kind()) else {
            return self.raw_default_gesture_handler(id, element, action);
        };
        let policy = element
            .widget
            .semantic_properties()
            .callbacks
            .gesture_policy;
        if !gesture_supports(callbacks, policy, action) {
            return None;
        }
        match action {
            SemanticActionKind::Activate => callbacks.on_tap.clone(),
            SemanticActionKind::LongPress => callbacks.on_long_press.clone(),
            _ => self.semantic_gesture_scroll_handler(
                element,
                action,
                policy,
                Some(callbacks),
                Some(callbacks),
            ),
        }
    }

    fn semantic_gesture_scroll_handler(
        &self,
        element: &Element,
        action: SemanticActionKind,
        policy: Option<GestureSemanticPolicy>,
        directional: Option<&GestureCallbacks>,
        pan: Option<&GestureCallbacks>,
    ) -> Option<Rc<dyn Fn() + 'static>> {
        let (axis, sign) = semantic_drag_axis(action)?;
        let size = self.renders.get(element.render.0)?.size;
        let primary_delta =
            axis.main_extent(size) * policy.unwrap_or_default().scroll_factor * sign;
        let delta = axis.offset(primary_delta, 0.);
        let world = self.render_world_transform(element.render);
        let local_position = Offset::new(size.width / 2., size.height / 2.);
        let global_position = world.transform_point(local_position);
        let start = DragStartDetails {
            source_time: None,
            local_position,
            global_position,
            kind: None,
        };
        let update = DragUpdateDetails {
            source_time: None,
            delta,
            primary_delta: Some(primary_delta),
            global_position,
            // Flutter creates this update with only globalPosition.
            local_position: global_position,
            kind: incular_core::PointerDeviceKind::Unknown,
        };
        let local_end = local_position + delta;
        let end = DragEndDetails {
            velocity: incular_gestures::Velocity::ZERO,
            primary_velocity: Some(0.),
            local_position: local_end,
            global_position: world.transform_point(local_end),
        };
        let directional = directional.map(|callbacks| {
            DragSemanticPhases::for_axis(callbacks, Some(axis)).bind(start, update, end)
        });
        let pan = pan.map(|callbacks| {
            DragSemanticPhases::for_axis(callbacks, None).bind(
                start,
                update,
                DragEndDetails {
                    primary_velocity: None,
                    ..end
                },
            )
        });
        Some(Rc::new(move || {
            if let Some(directional) = &directional {
                directional();
            }
            if let Some(pan) = &pan {
                pan();
            }
        }))
    }
}

fn selected_state(state: &SemanticState) -> Option<bool> {
    (state.has_selected_state || state.selected).then_some(state.selected)
}

fn choice_state_mask(state: &SemanticState) -> u8 {
    u8::from(state.checked.is_some())
        | (u8::from(selected_state(state).is_some()) << 1)
        | (u8::from(state.expanded.is_some()) << 2)
        | (u8::from(state.toggled.is_some()) << 3)
        | (u8::from(state.required_state().is_some()) << 4)
        | (u8::from(state.enabled_state().is_some()) << 5)
}

fn merge_checked_state(
    first: Option<CheckedState>,
    second: Option<CheckedState>,
) -> Option<CheckedState> {
    // Flutter's checked flag gives mixed state priority over true and false.
    match (first, second) {
        (Some(CheckedState::Indeterminate), _) | (_, Some(CheckedState::Indeterminate)) => {
            Some(CheckedState::Indeterminate)
        }
        (Some(CheckedState::Checked), _) | (_, Some(CheckedState::Checked)) => {
            Some(CheckedState::Checked)
        }
        (first, second) => first.or(second),
    }
}

fn merge_tristate(first: Option<bool>, second: Option<bool>) -> Option<bool> {
    // Flutter SemanticsFlags.merge: true > false > unspecified.
    match (first, second) {
        (Some(true), _) | (_, Some(true)) => Some(true),
        (Some(false), _) | (_, Some(false)) => Some(false),
        (None, None) => None,
    }
}

/// Overlays the fields `overlay` sets (differs from the default) onto `base`.
/// Used when a role-less Semantics wrapper annotates a widget with its own role.
fn overlay_semantic_state(base: &mut SemanticState, overlay: &SemanticState) {
    let old_alternates = if base.increased_value.is_some() || base.decreased_value.is_some() {
        base.text_attributes.clone()
    } else {
        None
    };
    let default = SemanticState::default();
    if let Some(enabled) = overlay.enabled_state() {
        base.set_enabled_state(Some(enabled));
    }
    if let Some(required) = overlay.required_state() {
        base.set_required_state(Some(required));
    }
    base.validation_result = base.validation_result.merge(overlay.validation_result);
    base.annotation_flags.overlay(overlay.annotation_flags);
    if !overlay.tags.is_empty() {
        base.tags.clone_from(&overlay.tags);
    }
    macro_rules! take {
        ($($field:ident),* $(,)?) => {
            $(if overlay.$field != default.$field { base.$field = overlay.$field.clone(); })*
        };
    }
    if overlay.sort_key.is_some() || overlay.custom_sort_key.is_some() {
        base.sort_key.clone_from(&overlay.sort_key);
        base.custom_sort_key.clone_from(&overlay.custom_sort_key);
    }
    take!(
        focused,
        focusable,
        declared_focused,
        declared_focusable,
        hit_test_behavior,
        selected,
        checked,
        expanded,
        read_only,
        editable,
        input_type,
        obscured,
        multiline,
        selection,
        item_index,
        set_size,
        table,
        busy,
        invalid,
        numeric_value,
        numeric_min,
        numeric_max,
        numeric_step,
        heading_level,
        level,
        toggled,
        hidden,
        live_region,
        text_direction,
        text_attributes,
        tooltip,
        link_url,
        identifier,
        controls_nodes,
        increased_value,
        decreased_value,
    );
    // Textual declarations override the corresponding base limit, even
    // when blank or invalid. The other bound stays inherited.
    if overlay.value_bounds_text.is_some() || base.value_bounds_text.is_some() {
        let overlay_bounds = overlay.value_bounds_text.as_deref();
        let bounds = Arc::make_mut(base.value_bounds_text.get_or_insert_with(Arc::default));
        if let Some(min) = overlay_bounds.and_then(|bounds| bounds.min.as_ref()) {
            bounds.min = Some(min.clone());
            base.numeric_min = overlay.numeric_min;
        } else if overlay.numeric_min.is_some() {
            bounds.min = None;
        }
        if let Some(max) = overlay_bounds.and_then(|bounds| bounds.max.as_ref()) {
            bounds.max = Some(max.clone());
            base.numeric_max = overlay.numeric_max;
        } else if overlay.numeric_max.is_some() {
            bounds.max = None;
        }
        if bounds.min.is_none() && bounds.max.is_none() {
            base.value_bounds_text = None;
        }
    }
    let alternate_attributes = |replace: bool| {
        if replace {
            overlay.text_attributes.as_deref()
        } else {
            old_alternates.as_deref()
        }
    };
    for (increased, attributes) in [
        (
            true,
            alternate_attributes(overlay.increased_value.is_some()),
        ),
        (
            false,
            alternate_attributes(overlay.decreased_value.is_some()),
        ),
    ] {
        let selected = attributes.map_or(&[][..], |data| {
            if increased {
                data.increased_value.as_slice()
            } else {
                data.decreased_value.as_slice()
            }
        });
        let current = base.text_attributes.as_deref().map_or(&[][..], |data| {
            if increased {
                data.increased_value.as_slice()
            } else {
                data.decreased_value.as_slice()
            }
        });
        if selected != current {
            let data = Arc::make_mut(base.text_attributes.get_or_insert_with(Arc::default));
            let destination = if increased {
                &mut data.increased_value
            } else {
                &mut data.decreased_value
            };
            destination.clear();
            destination.extend_from_slice(selected);
            if data.is_empty() {
                base.text_attributes = None;
            }
        }
    }
}

/// Sorts semantic edges, `(parent, sequence, child)`, by parent and then in
/// logical order. Edges of one parent and sequence keep their order.
fn sort_edges(edges: &mut [(u32, u32, ElementId)]) {
    edges.sort_by_key(|&(parent, sequence, _)| (parent, sequence));
}

fn contains_sorted(ids: &[SemanticNodeId], id: SemanticNodeId) -> bool {
    ids.binary_search_by_key(&id.0, |node| node.0).is_ok()
}

/// Whether `entry` and its subtree are excluded from semantics.
fn semantics_hidden(tree: &WidgetTree, entry: &Element) -> bool {
    entry.widget.semantic_properties().hidden
        || matches!(
            entry.widget.kind(),
            WidgetKind::Visibility { visible: false, hidden, .. } if !hidden.semantics
        )
        // Use this mount's snapshot: a late signal write can be waiting
        // for the next frame, or already presented in a different view.
        || (matches!(entry.widget.kind(), WidgetKind::Opacity { .. })
            && !entry.widget.semantic_properties().always_include_semantics
            && tree.renders.get(entry.render.0)
                .and_then(|node| super::painting::effective_opacity(node.object.kind()))
                .is_some_and(incular_rendering::opacity_is_transparent))
}

type TraversalSortKey<'a> = incular_semantics::SemanticsSortKeyRef<'a>;

/// The sort key a widget's explicit semantics declares, if any.
pub(super) fn widget_sort_key(widget: &Widget) -> Option<TraversalSortKey<'_>> {
    let state = &widget.semantic_properties().explicit.as_ref()?.state;
    state
        .custom_sort_key
        .as_ref()
        .map(TraversalSortKey::Custom)
        .or_else(|| state.sort_key.as_ref().map(TraversalSortKey::Ordinal))
}

/// Adjacent keys share a sort run only when their concrete type and name
/// agree. Unkeyed siblings retain their existing order.
fn sort_keys_compatible(
    left: Option<TraversalSortKey<'_>>,
    right: Option<TraversalSortKey<'_>>,
) -> bool {
    match (left, right) {
        (None, None) => true,
        (Some(left), Some(right)) => left.shares_group_with(right),
        _ => false,
    }
}

fn explicit_focus_block(entry: &Element) -> AccessibilityFocusBlockType {
    entry
        .widget
        .semantic_properties()
        .explicit
        .as_ref()
        .map_or(AccessibilityFocusBlockType::None, |explicit| {
            explicit.state.accessibility_focus_block_type
        })
}

fn effective_focus_block(entry: &Element, inherited: bool) -> AccessibilityFocusBlockType {
    if inherited {
        AccessibilityFocusBlockType::BlockSubtree
    } else {
        explicit_focus_block(entry)
    }
}

fn can_own_blocked_labels(entry: &Element, block: AccessibilityFocusBlockType) -> bool {
    block == AccessibilityFocusBlockType::BlockSubtree
        && entry.widget.semantic_properties().explicit.is_some()
        && !keeps_explicit_child_nodes(entry)
}

fn bare_header_state(state: &SemanticState) -> bool {
    let mut flags = SemanticAnnotationFlags::default();
    flags.set(SemanticAnnotationFlag::Header, true);
    *state
        == SemanticState {
            annotation_flags: flags,
            ..SemanticState::default()
        }
}

fn can_own_native_header(entry: &Element) -> bool {
    !cfg!(all(target_arch = "wasm32", target_os = "unknown"))
        && !entry.children.is_empty()
        && !keeps_explicit_child_nodes(entry)
        && entry
            .widget
            .semantic_properties()
            .explicit
            .as_ref()
            .is_some_and(|node| node.role != SemanticRole::GenericContainer)
}

/// A non-boundary annotation can absorb the label whose validity it
/// describes. Explicit child boundaries and independent actions stay separate.
fn can_own_validation_labels(entry: &Element) -> bool {
    let properties = entry.widget.semantic_properties();
    let Some(explicit) = properties.explicit.as_deref() else {
        return false;
    };
    let state = &explicit.state;
    !entry.children.is_empty()
        && explicit.role == SemanticRole::GenericContainer
        && explicit.label.is_none()
        && explicit.value.is_none()
        && explicit.description.is_none()
        && explicit.actions.is_empty()
        && !properties.merge_descendants
        && properties.callbacks.is_none()
        && state.effective_validation_result() != SemanticValidationResult::None
        && *state
            == (SemanticState {
                text_direction: state.text_direction,
                invalid: state.invalid,
                validation_result: state.validation_result,
                // A boundary still absorbs its plain children's labels.
                container: state.container,
                ..SemanticState::default()
            })
}

fn can_own_control_relations(entry: &Element) -> bool {
    entry
        .widget
        .semantic_properties()
        .explicit
        .as_ref()
        .is_some_and(|data| data.state.controls_nodes.is_some() && !data.state.explicit_child_nodes)
}

impl MergedSliderValues {
    fn absorb(&mut self, state: &SemanticState) {
        let attributes = state.text_attributes.as_deref();
        if self.increased.is_none() {
            self.increased = attributed_nonempty(
                state.increased_value.as_deref(),
                attributes.map_or(&[][..], |attributes| &attributes.increased_value),
            );
        }
        if self.decreased.is_none() {
            self.decreased = attributed_nonempty(
                state.decreased_value.as_deref(),
                attributes.map_or(&[][..], |attributes| &attributes.decreased_value),
            );
        }
    }

    fn apply(self, state: &mut SemanticState) {
        for (target, fallback, increases) in [
            (&mut state.increased_value, self.increased, true),
            (&mut state.decreased_value, self.decreased, false),
        ] {
            if target.as_ref().is_none_or(String::is_empty)
                && let Some(value) = fallback
            {
                let (text, attributes) = value.into_parts();
                *target = Some(text);
                if state.text_attributes.is_some() || !attributes.is_empty() {
                    let fields =
                        Arc::make_mut(state.text_attributes.get_or_insert_with(Arc::default));
                    if increases {
                        fields.increased_value = attributes;
                    } else {
                        fields.decreased_value = attributes;
                    }
                }
            }
        }
    }
}

fn attributed_nonempty(
    value: Option<&str>,
    attributes: &[StringAttribute],
) -> Option<AttributedString> {
    let text = value.filter(|text| !text.is_empty())?;
    Some(
        AttributedString::try_with_attributes(text, attributes.iter().cloned())
            .unwrap_or_else(|_| AttributedString::new(text)),
    )
}

fn routed_semantic_value(node: &ExplicitSemantics) -> Option<AttributedString> {
    attributed_nonempty(
        node.value.as_deref(),
        node.state
            .text_attributes
            .as_ref()
            .map_or(&[][..], |text| text.value.as_slice()),
    )
}

fn take_routed_semantic_value(entry: &Element, merged: &mut MergedSemanticSummary) {
    if merged.routed_value.is_none() {
        merged.routed_value = entry
            .widget
            .semantic_properties()
            .explicit
            .as_deref()
            .and_then(routed_semantic_value)
            .map(Box::new);
    }
}

fn apply_routed_semantic_value(
    routed: Option<Box<AttributedString>>,
    value: &mut Option<String>,
    state: &mut SemanticState,
) {
    // Flutter retains its own nonempty value before absorbing a fragment.
    if value.as_ref().is_none_or(String::is_empty)
        && let Some(routed) = routed
    {
        let (text, attributes) = routed.into_parts();
        *value = Some(text);
        if state.text_attributes.is_some() || !attributes.is_empty() {
            Arc::make_mut(state.text_attributes.get_or_insert_with(Arc::default)).value =
                attributes;
        }
    }
}

/// Ordinary unbounded semantics annotations with only a label and/or hint
/// contribute text without introducing a structural or interactive boundary.
fn is_simple_semantic_text(entry: &Element) -> bool {
    is_simple_semantic_text_fragment(entry, false)
}

// A delegate explicitly selects value text and child tags. Ordinary implicit
// text merging must keep those fields from being silently absorbed.
fn is_simple_semantic_text_fragment(entry: &Element, delegated: bool) -> bool {
    let properties = entry.widget.semantic_properties();
    !properties.merge_descendants
        && !properties.block_user_actions
        && !properties.block_previous_siblings
        && properties.paragraph_parts.is_none()
        && !matches!(
            entry.widget.kind(),
            WidgetKind::Button(_)
                | WidgetKind::Image { .. }
                | WidgetKind::Gesture { .. }
                | WidgetKind::RawInput { .. }
                | WidgetKind::TextField(_)
                | WidgetKind::SelectableText { .. }
                | WidgetKind::Scroll { .. }
                | WidgetKind::ListWheelScrollView { .. }
                | WidgetKind::SliverViewport { .. }
                | WidgetKind::Table { .. }
                | WidgetKind::IndexedSemantics { .. }
        )
        && (delegated || properties.tag_for_children.is_none())
        && properties.locale_for_subtree.is_none()
        && properties.description.is_none()
        && properties.label.is_none()
        && properties.callbacks.is_none()
        && properties.explicit.as_ref().is_some_and(|explicit| {
            explicit.role == SemanticRole::GenericContainer
                && (explicit.label.is_some()
                    || explicit.description.is_some()
                    || (delegated && explicit.value.is_some()))
                && (delegated || explicit.value.is_none())
                && explicit.actions.is_empty()
                && explicit.state
                    == SemanticState {
                        text_direction: explicit.state.text_direction,
                        text_attributes: explicit.state.text_attributes.clone(),
                        ..SemanticState::default()
                    }
        })
}

/// A raw Semantics button's role and action do not make compatible
/// text fragments explicit children. Independent controls still split.
fn can_own_button_labels(entry: &Element) -> bool {
    entry
        .widget
        .semantic_properties()
        .explicit
        .as_ref()
        .is_some_and(|node| {
            node.role == SemanticRole::Button
                && node.state.container
                && !node.state.explicit_child_nodes
        })
}

/// A plain semantics container forms a node but lets compatible labels
/// contribute implicitly unless explicitChildNodes says otherwise.
fn can_own_implicit_container_labels(entry: &Element) -> bool {
    let properties = entry.widget.semantic_properties();
    properties.callbacks.is_none()
        && properties.explicit.as_ref().is_some_and(|node| {
            let state = &node.state;
            state.container
                && node.role == SemanticRole::GenericContainer
                && node.actions.is_empty()
                && *state
                    == SemanticState {
                        container: true,
                        text_direction: state.text_direction,
                        text_attributes: state.text_attributes.clone(),
                        ..SemanticState::default()
                    }
        })
}

/// A container's custom action describes the row's ordinary text,
/// not a new anonymous sibling. Separate child boundaries and actions
/// remain separate under the normal compatible-label merge rules.
fn can_own_custom_action_labels(entry: &Element) -> bool {
    let properties = entry.widget.semantic_properties();
    !entry.children.is_empty()
        && !keeps_explicit_child_nodes(entry)
        && properties.explicit.as_ref().is_some_and(|annotation| {
            annotation.state.container && annotation.role == SemanticRole::GenericContainer
        })
        && properties
            .callbacks
            .custom
            .iter()
            .any(|action| action.callback.is_some())
}

fn can_own_hint_value(entry: &Element, block: AccessibilityFocusBlockType) -> bool {
    let properties = entry.widget.semantic_properties();
    block == AccessibilityFocusBlockType::None
        && !entry.children.is_empty()
        && !properties.merge_descendants
        && !keeps_explicit_child_nodes(entry)
        && properties
            .explicit
            .as_ref()
            .is_some_and(|data| data.state.container && data.role == SemanticRole::GenericContainer)
}

/// Whether a merging element keeps its children as separate nodes
/// (Flutter's `explicitChildNodes`).
fn keeps_explicit_child_nodes(entry: &Element) -> bool {
    entry
        .widget
        .semantic_properties()
        .explicit
        .as_ref()
        .is_some_and(|explicit| explicit.state.explicit_child_nodes)
}

/// Whether `entry` only lays out or paints its children, so it can have no
/// node wherever it is and whatever is below it. Most elements are such
/// wrappers. The kinds are those `collect_semantics_inner` gives a role
/// without semantic properties, or lets merge what is below them.
fn never_has_semantic_node(entry: &Element) -> bool {
    !entry.widget.has_semantic_properties()
        && !matches!(
            entry.widget.kind(),
            WidgetKind::Button(_)
                | WidgetKind::Gesture { .. }
                | WidgetKind::IndexedSemantics { .. }
                | WidgetKind::ListWheelScrollView { .. }
                | WidgetKind::RawInput { .. }
                | WidgetKind::Scroll { .. }
                | WidgetKind::SelectableText { .. }
                | WidgetKind::SliverViewport { .. }
                | WidgetKind::Table { .. }
                | WidgetKind::Text { .. }
                | WidgetKind::TextField(_)
                | WidgetKind::TwoDimensionalScrollView { .. }
        )
}

fn absorbs_descendant_semantics(entry: &Element) -> bool {
    entry.widget.semantic_properties().merge_descendants && !keeps_explicit_child_nodes(entry)
}

fn merged_editor_action(action: SemanticActionKind) -> bool {
    matches!(
        action,
        SemanticActionKind::SetText
            | SemanticActionKind::SetSelection
            | SemanticActionKind::MoveCursorForwardByCharacter
            | SemanticActionKind::MoveCursorBackwardByCharacter
            | SemanticActionKind::MoveCursorForwardByWord
            | SemanticActionKind::MoveCursorBackwardByWord
    )
}

fn editor_semantic_clipboard_options(
    spec: &super::specs::TextFieldSpec,
) -> Option<crate::ToolbarOptions> {
    if spec.legacy_selection_controls {
        spec.toolbar_options
            .filter(|options| *options != crate::ToolbarOptions::EMPTY)
    } else {
        Some(crate::ToolbarOptions::for_field(
            spec.read_only,
            spec.obscure_text,
        ))
    }
}

pub(super) fn semantic_action_is_executable(
    kind: &WidgetKind,
    action: SemanticActionKind,
    callbacks: &SemanticCallbacks,
) -> bool {
    if callbacks.supports(action) {
        return true;
    }
    match action {
        SemanticActionKind::Focus
        | SemanticActionKind::Custom
        | SemanticActionKind::Dismiss
        | SemanticActionKind::Expand
        | SemanticActionKind::Collapse
        | SemanticActionKind::DidGainAccessibilityFocus
        | SemanticActionKind::DidLoseAccessibilityFocus => false,
        // Advertised only inside a viewport; the dispatch reports whether a
        // viewport actually moved.
        SemanticActionKind::ShowOnScreen => true,
        SemanticActionKind::Activate => {
            matches!(
                kind,
                WidgetKind::Button(spec)
                    if spec.enabled && (spec.has_callback || spec.action != ActionId(0))
            ) || gesture_can_execute(kind, callbacks.gesture_policy, action)
        }
        SemanticActionKind::LongPress => {
            gesture_can_execute(kind, callbacks.gesture_policy, action)
        }
        SemanticActionKind::ScrollLeft
        | SemanticActionKind::ScrollRight
        | SemanticActionKind::ScrollUp
        | SemanticActionKind::ScrollDown => {
            matches!(
                kind,
                WidgetKind::Scroll { .. }
                    | WidgetKind::SliverViewport { .. }
                    | WidgetKind::ListWheelScrollView { .. }
            ) || matches!(kind, WidgetKind::TwoDimensionalScrollView { config } if !config.exclude_from_semantics)
                || gesture_can_execute(kind, callbacks.gesture_policy, action)
        }
        SemanticActionKind::SetText
        | SemanticActionKind::SetSelection
        | SemanticActionKind::Copy
        | SemanticActionKind::Cut
        | SemanticActionKind::Paste
        | SemanticActionKind::MoveCursorForwardByCharacter
        | SemanticActionKind::MoveCursorBackwardByCharacter
        | SemanticActionKind::MoveCursorForwardByWord
        | SemanticActionKind::MoveCursorBackwardByWord => {
            matches!(kind, WidgetKind::TextField(_))
        }
        SemanticActionKind::ScrollForward
        | SemanticActionKind::ScrollBackward
        | SemanticActionKind::ScrollToOffset => {
            matches!(
                kind,
                WidgetKind::Scroll { .. }
                    | WidgetKind::SliverViewport { .. }
                    | WidgetKind::ListWheelScrollView { .. }
            ) || matches!(kind, WidgetKind::TwoDimensionalScrollView { config } if !config.exclude_from_semantics)
        }
        SemanticActionKind::Increment | SemanticActionKind::Decrement => {
            // A keyboard listener services increment/decrement through key
            // dispatch even without a bound semantic callback. The affordance
            // belongs to the listener's own node: opting out via
            // include_semantics withdraws exactly this advertisement while
            // child semantics and keyboard dispatch keep working. Execution
            // shares the same predicate through the dispatch walk.
            matches!(
                kind,
                WidgetKind::Gesture { callbacks, .. } if callbacks.services_semantic_keys()
            )
        }
    }
}

pub(super) fn widget_text(widget: &Widget) -> Option<String> {
    // Fragments join with one space in tree order, in one allocation.
    fn gather<'a>(widget: &'a Widget, fragments: &mut smallvec::SmallVec<[&'a str; 8]>) {
        match widget.kind() {
            WidgetKind::Text { text, .. } | WidgetKind::SelectableText { text, .. } => {
                fragments.push(text);
            }
            _ => {
                with_recursive_tree_stack(|| {
                    for child in widget.children_refs() {
                        gather(child, fragments);
                    }
                });
            }
        }
    }
    let mut fragments = smallvec::SmallVec::new();
    gather(widget, &mut fragments);
    (!fragments.is_empty()).then(|| fragments.join(" "))
}
