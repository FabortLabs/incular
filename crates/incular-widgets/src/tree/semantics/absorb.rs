//! Merges nested annotations into one node by Flutter's rule.
//!
//! In Flutter a `Semantics`, `Focus` or `GestureDetector` only describes a
//! part of a node. What they say goes up into the closest annotation above,
//! unless one of the two is a boundary or both say the same kind of thing
//! (`SemanticsConfiguration.isCompatibleWith` and `absorb`). So a labelled
//! switch is one stop for a screen reader and not two.
//!
//! Collection gives every annotated element a node. This step runs before
//! they are published and folds the compatible ones together, from the leaves
//! up. The tree remembers who went into whom: an action on the published node
//! is carried out by the element that offered it, and a change of an absorbed
//! element collects its owner again.

use super::*;
use crate::tree::focus::annotated_focus_node;

/// Which published node speaks for which elements.
#[derive(Default)]
pub(in crate::tree) struct AbsorbedSemantics {
    /// An absorbed element to the element whose node has its semantics.
    owners: FastHashMap<ElementId, ElementId>,
    parts: FastHashMap<ElementId, Vec<AbsorbedPart>>,
}

struct AbsorbedPart {
    element: ElementId,
    actions: u32,
    custom: Box<[CustomSemanticsActionId]>,
}

impl AbsorbedSemantics {
    pub(in crate::tree) fn is_empty(&self) -> bool {
        self.owners.is_empty()
    }

    pub(in crate::tree) fn owner(&self, element: ElementId) -> Option<ElementId> {
        if self.owners.is_empty() {
            return None;
        }
        self.owners.get(&element).copied()
    }

    pub(super) fn absorbs(&self, element: ElementId) -> bool {
        !self.parts.is_empty() && self.parts.contains_key(&element)
    }

    /// Forgets an unmounted element.
    pub(in crate::tree) fn remove(&mut self, element: ElementId) {
        remove_rare(&mut self.owners, &element);
        self.release(element);
    }

    /// Lets go of everything `owner` absorbed.
    fn release(&mut self, owner: ElementId) {
        for part in remove_rare(&mut self.parts, &owner).unwrap_or_default() {
            if self.owners.get(&part.element) == Some(&owner) {
                self.owners.remove(&part.element);
            }
        }
    }
}

/// What decides whether two annotations fit into one node. Two that claim the
/// same slot or action do not.
#[derive(Clone, Copy, PartialEq)]
struct Claims<'a> {
    actions: u32,
    slots: u32,
    blocks_focus: bool,
    hit_test: SemanticsHitTestBehavior,
    /// The locale it sets for what is below, not one it inherits.
    locale: Option<&'a str>,
    traversal_child: Option<&'a str>,
}

const ROLE: u32 = 1 << 10;
const SLOTS: u32 = 11;

const fn action_bit(action: SemanticActionKind) -> u32 {
    1 << action as u32
}

fn action_bits(actions: &[SemanticActionKind], state: &SemanticState) -> u32 {
    let offered = actions
        .iter()
        .fold(0, |bits, &action| bits | action_bit(action));
    // A masked action still conflicts, as in Flutter.
    state
        .blocked_user_actions
        .iter()
        .fold(offered, |bits, action| bits | action_bit(action))
}

/// Whether the role says no more than that there is something.
const fn is_plain(role: SemanticRole) -> bool {
    matches!(role, SemanticRole::GenericContainer | SemanticRole::Text)
}

impl<'a> Claims<'a> {
    fn new(
        entry: &'a Element,
        role: SemanticRole,
        value: Option<&str>,
        actions: &[SemanticActionKind],
        state: &'a SemanticState,
    ) -> Self {
        use SemanticAnnotationFlag as Flag;
        let mut slots = 0;
        for (bit, flag) in [
            Flag::Button,
            Flag::Slider,
            Flag::KeyboardKey,
            Flag::Link,
            Flag::TextField,
            Flag::Header,
            Flag::Image,
            Flag::MutuallyExclusiveGroup,
            Flag::ScopesRoute,
            Flag::NamesRoute,
        ]
        .into_iter()
        .enumerate()
        {
            slots |= u32::from(state.annotation_flags.get(flag) == Some(true)) << bit;
        }
        if role == SemanticRole::Image {
            slots |= 1 << Flag::Image as u32;
        }
        // Flutter's flags that mean a role, besides the roles themselves.
        if !is_plain(role)
            || [
                Flag::Slider,
                Flag::KeyboardKey,
                Flag::Link,
                Flag::TextField,
                Flag::Image,
                Flag::ScopesRoute,
            ]
            .into_iter()
            .any(|flag| state.annotation_flags.get(flag) == Some(true))
        {
            slots |= ROLE;
        }
        for (bit, claimed) in [
            state.checked.is_some(),
            selected_state(state).is_some(),
            state.enabled_state().is_some(),
            state.toggled.is_some(),
            state.expanded.is_some(),
            state.required_state().is_some(),
            // A blocked focus node is not focusable, but still says so.
            state.focusable
                || state.declared_input_focusable().is_some()
                || annotated_focus_node(entry.widget.kind()).is_some(),
            state.hidden,
            state.obscured,
            state.multiline,
            state.read_only,
            state.live_region,
            state.has_implicit_scrolling,
            state.max_value_length.is_some(),
            state.current_value_length.is_some(),
            state.numeric_min.is_some(),
            state.numeric_max.is_some(),
            value.is_some_and(|value| !value.is_empty()),
        ]
        .into_iter()
        .enumerate()
        {
            slots |= u32::from(claimed) << (SLOTS as usize + bit);
        }
        Self {
            actions: action_bits(actions, state),
            slots,
            blocks_focus: state.accessibility_focus_block_type.blocks_focus(),
            hit_test: state.hit_test_behavior,
            locale: entry
                .widget
                .semantic_properties()
                .locale_for_subtree
                .as_deref(),
            traversal_child: state
                .traversal_links
                .as_ref()
                .and_then(|links| links.child_identifier.as_deref()),
        }
    }

    /// Whether the two differ in something every part of a node shares.
    fn belongs_elsewhere(&self, parent: &Self) -> bool {
        self.blocks_focus != parent.blocks_focus
            || self.hit_test != SemanticsHitTestBehavior::Defer
            || parent.hit_test != SemanticsHitTestBehavior::Defer
            || self.locale != parent.locale
            || self.traversal_child != parent.traversal_child
    }
}

/// Slots that one and that several of the parts claim.
#[derive(Clone, Copy, Default)]
struct Taken {
    actions: [u32; 2],
    slots: [u32; 2],
}

impl Taken {
    fn add(&mut self, claims: &Claims<'_>) {
        self.actions[1] |= self.actions[0] & claims.actions;
        self.actions[0] |= claims.actions;
        self.slots[1] |= self.slots[0] & claims.slots;
        self.slots[0] |= claims.slots;
    }

    fn conflicts(&self, claims: &Claims<'_>) -> bool {
        self.actions[1] & claims.actions != 0 || self.slots[1] & claims.slots != 0
    }
}

/// Buffers of the step, kept from pass to pass.
#[derive(Default)]
pub(super) struct AbsorbScratch {
    builds: FastHashMap<ElementId, u32>,
    /// The edges of the children that go into the parent at hand.
    fitting: Vec<usize>,
    /// The start of every parent's children in the sorted edges.
    first: Vec<u32>,
    /// Where the children of an absorbed build went.
    moved: Vec<u32>,
    /// Edges of children that a retained node leaves behind.
    left: Vec<(u32, u32, ElementId)>,
    retained: Vec<ElementId>,
    /// Retained nodes that are no longer published.
    pub(super) gone: Vec<SemanticNodeId>,
}

const KEPT: u32 = u32::MAX;

impl WidgetTree {
    /// Folds compatible nodes together. Returns `false` if a node that was
    /// collected alone now fits into its parent, or no longer does: everything
    /// has to be collected again to find out how.
    pub(super) fn absorb_compatible_semantics(
        &mut self,
        scratch: &mut SemanticsScratch,
        full: bool,
    ) -> bool {
        let SemanticsScratch {
            builds,
            edges,
            absorb: scratch,
            ..
        } = scratch;
        scratch.gone.clear();
        let mut absorbed = std::mem::take(&mut self.absorbed_semantics);
        let mut any_parent = false;
        for build in builds.iter() {
            if let Collected::Full(build) = build {
                absorbed.remove(build.element);
                any_parent |= self.can_absorb(build.element, build.role, &build.state);
            }
        }
        if any_parent && !edges.is_empty() {
            self.absorb_children(builds, edges, scratch, &mut absorbed);
        }
        self.absorbed_semantics = absorbed;
        full || !builds.iter().any(|build| {
            matches!(build, Collected::Full(build)
                if self.regroups_with_parent(build, builds, edges))
        })
    }

    fn absorb_children(
        &self,
        builds: &mut Vec<Collected>,
        edges: &mut Vec<(u32, u32, ElementId)>,
        scratch: &mut AbsorbScratch,
        absorbed: &mut AbsorbedSemantics,
    ) {
        let AbsorbScratch {
            builds: indices,
            fitting,
            first,
            moved,
            left,
            retained,
            gone,
        } = scratch;
        indices.clear();
        indices.extend(
            builds
                .iter()
                .enumerate()
                .map(|(index, build)| (build.element(), index as u32)),
        );
        edges.sort_unstable_by_key(|&(parent, sequence, _)| (parent, sequence));
        first.clear();
        let mut cursor = 0;
        for index in 0..=builds.len() as u32 {
            while edges.get(cursor).is_some_and(|edge| edge.0 < index) {
                cursor += 1;
            }
            first.push(cursor as u32);
        }
        moved.clear();
        moved.resize(builds.len(), KEPT);
        left.clear();
        // Children are collected after their parent, so going backwards every
        // child is complete before its parent looks at it.
        for index in (0..builds.len()).rev() {
            let children = first[index] as usize..first[index + 1] as usize;
            if children.is_empty() {
                continue;
            }
            let Collected::Full(parent) = &builds[index] else {
                continue;
            };
            if !self.can_absorb(parent.element, parent.role, &parent.state) {
                continue;
            }
            let own = Claims::new(
                self.element_live(parent.element, "a collected element is mounted"),
                parent.role,
                parent.value.as_deref(),
                &parent.actions,
                &parent.state,
            );
            let mut taken = Taken::default();
            taken.add(&own);
            for &(_, _, child) in &edges[children.clone()] {
                if let Some(claims) = self.fragment(child, parent.element, indices, builds) {
                    taken.add(&claims);
                }
            }
            fitting.clear();
            fitting.extend(children.filter(|&slot| {
                self.fragment(edges[slot].2, parent.element, indices, builds)
                    .is_some_and(|claims| {
                        !taken.conflicts(&claims) && !claims.belongs_elsewhere(&own)
                    })
            }));
            for &slot in &*fitting {
                let child = edges[slot].2;
                let part = match indices.get(&child).copied() {
                    Some(at) if matches!(builds[at as usize], Collected::Full(_)) => {
                        moved[at as usize] = index as u32;
                        let Collected::Full(part) = builds[at as usize].take() else {
                            unreachable!("checked above");
                        };
                        if let Some(&id) = self.semantic_ids.get(&child) {
                            gone.push(id);
                        }
                        part
                    }
                    collected => {
                        let id = self.semantic_ids[&child];
                        let node = self.semantics.node(id).expect("a retained node is live");
                        gone.push(id);
                        if let Some(at) = collected {
                            moved[at as usize] = index as u32;
                        } else if !node.children.is_empty() {
                            // It was lent from a clean branch, so its children
                            // are not collected; they stay, one level higher.
                            let from = left.len();
                            for below in self
                                .semantic_children(
                                    child,
                                    self.element_live(child, "a lent node is mounted"),
                                )
                                .iter()
                            {
                                self.retained_semantic_edges(*below, index as u32, left, retained);
                            }
                            for edge in &mut left[from..] {
                                edge.1 = edges[slot].1;
                            }
                        }
                        SemanticBuild {
                            element: child,
                            role: node.role,
                            label: node.label.clone(),
                            value: node.value.clone(),
                            description: node.description.clone(),
                            bounds: node.bounds,
                            reveal_bounds: None,
                            state: node.state.clone(),
                            actions: node.actions.clone(),
                            order_stands: false,
                        }
                    }
                };
                // Mark the edge to the child as gone.
                edges[slot].1 = KEPT;
                let Collected::Full(parent) = &mut builds[index] else {
                    unreachable!("the parent is a whole build");
                };
                absorbed.record(parent.element, &part);
                absorb(parent, part);
            }
        }
        if moved.iter().all(|&to| to == KEPT) && gone.is_empty() {
            return;
        }
        // The children of an absorbed node move up to its owner, in its place.
        let destination = |mut parent: u32| {
            while let Some(&to) = moved.get(parent as usize)
                && to != KEPT
            {
                parent = to;
            }
            parent
        };
        edges.retain(|edge| edge.1 != KEPT);
        for edge in edges.iter_mut() {
            edge.0 = destination(edge.0);
        }
        if !left.is_empty() {
            // Those left by one node come in order and share its number, which
            // no other edge has any more.
            edges.extend(
                left.drain(..)
                    .map(|(parent, at, child)| (destination(parent), at, child)),
            );
        }
        edges.sort_by_key(|&(parent, sequence, _)| (parent, sequence));
        for (sequence, edge) in edges.iter_mut().enumerate() {
            edge.1 = sequence as u32;
        }
        let mut next = 0;
        first.clear();
        first.extend(moved.iter().map(|&to| {
            let at = next;
            next += u32::from(to == KEPT);
            at
        }));
        for edge in edges.iter_mut() {
            if let Some(&at) = first.get(edge.0 as usize) {
                edge.0 = at;
            }
        }
        let mut index = 0;
        builds.retain(|_| {
            index += 1;
            moved[index - 1] == KEPT
        });
    }

    /// What `child` claims of the node of `parent`, or `None` if it needs a
    /// node of its own.
    fn fragment<'a>(
        &'a self,
        child: ElementId,
        parent: ElementId,
        indices: &FastHashMap<ElementId, u32>,
        builds: &'a [Collected],
    ) -> Option<Claims<'a>> {
        let (role, value, actions, state) =
            match indices.get(&child).map(|&at| &builds[at as usize]) {
                Some(Collected::Full(build)) => (
                    build.role,
                    build.value.as_deref(),
                    &*build.actions,
                    &build.state,
                ),
                _ => {
                    let node = self.semantics.node(*self.semantic_ids.get(&child)?)?;
                    (
                        node.role,
                        node.value.as_deref(),
                        &*node.actions,
                        &node.state,
                    )
                }
            };
        let entry = self.elements.get(child.0)?;
        (self.is_fragment(child, role, state) && !self.shows_in_overlay(child, parent))
            .then(|| Claims::new(entry, role, value, actions, state))
    }

    /// Whether what is below may go into this node.
    fn can_absorb(&self, element: ElementId, role: SemanticRole, state: &SemanticState) -> bool {
        !state.explicit_child_nodes
            && !has_structure(role)
            && self.elements.get(element.0).is_some_and(|entry| {
                !entry.children.is_empty()
                    && !matches!(
                        entry.widget.kind(),
                        WidgetKind::Text { .. }
                            | WidgetKind::TextField(_)
                            | WidgetKind::Table { .. }
                            | WidgetKind::Scroll { .. }
                            | WidgetKind::SliverViewport { .. }
                            | WidgetKind::ListWheelScrollView { .. }
                            | WidgetKind::TwoDimensionalScrollView { .. }
                    )
            })
            && !self.child_configuration_routes.routes(element)
    }

    /// Whether this node only describes a part of one, so that it may go into
    /// the one above.
    fn is_fragment(&self, element: ElementId, role: SemanticRole, state: &SemanticState) -> bool {
        !state.container
            && !state.explicit_child_nodes
            && state.identifier.is_none()
            && state.platform_view_id.is_none()
            && !has_structure(role)
            && !self.child_configuration_routes.routes(element)
            && self.elements.get(element.0).is_some_and(|entry| {
                entry.widget.semantic_properties().paragraph_parts.is_none()
                    && !matches!(
                        entry.widget.kind(),
                        WidgetKind::Table { .. }
                            | WidgetKind::Scroll { .. }
                            | WidgetKind::SliverViewport { .. }
                            | WidgetKind::ListWheelScrollView { .. }
                            | WidgetKind::TwoDimensionalScrollView { .. }
                    )
            })
    }

    /// Whether `element` is in a popup that is mounted below `parent`. It
    /// belongs to the overlay and not to what is around its anchor.
    fn shows_in_overlay(&self, element: ElementId, parent: ElementId) -> bool {
        if self.tracked.transient_portals.is_empty() {
            return false;
        }
        std::iter::successors(Some(element), |id| {
            self.elements.get(id.0).and_then(|entry| entry.parent)
        })
        .take_while(|&id| id != parent)
        .filter_map(|id| self.elements.get(id.0))
        .any(|entry| self.transient_popup_marker(entry.render).is_some())
    }

    /// Whether a node that was collected without its parent claims something
    /// else than before, while the parent could take or give it up.
    fn regroups_with_parent(
        &self,
        build: &SemanticBuild,
        builds: &[Collected],
        edges: &[(u32, u32, ElementId)],
    ) -> bool {
        let Some(node) = self
            .semantic_ids
            .get(&build.element)
            .and_then(|&id| self.semantics.node(id))
        else {
            return false;
        };
        let entry = self.element_live(build.element, "a collected element is mounted");
        let claims = |role, value: Option<&String>, actions, state| {
            self.is_fragment(build.element, role, state)
                .then(|| Claims::new(entry, role, value.map(String::as_str), actions, state))
        };
        if claims(node.role, node.value.as_ref(), &node.actions, &node.state)
            == claims(
                build.role,
                build.value.as_ref(),
                &build.actions,
                &build.state,
            )
            || edges.iter().any(|&(parent, _, child)| {
                child == build.element
                    && matches!(builds.get(parent as usize), Some(Collected::Full(_)))
            })
        {
            return false;
        }
        let mut parent = entry.parent;
        while let Some(id) = parent {
            if let Some(node) = self
                .semantic_ids
                .get(&id)
                .and_then(|&id| self.semantics.node(id))
            {
                return self.can_absorb(id, node.role, &node.state);
            }
            parent = self.elements.get(id.0).and_then(|entry| entry.parent);
        }
        false
    }

    /// The element that carries out `action` for the node of `element`: one
    /// whose semantics went into the node, or `element` itself.
    #[doc(hidden)]
    #[must_use]
    pub fn semantic_action_element(
        &self,
        element: ElementId,
        action: &SemanticAction,
    ) -> ElementId {
        let Some(parts) = self.absorbed_semantics.parts.get(&element) else {
            return element;
        };
        parts
            .iter()
            .find(|part| match action {
                SemanticAction::Custom(id) => part.custom.contains(id),
                _ => part.actions & action_bit(action.kind()) != 0,
            })
            .map_or(element, |part| part.element)
    }
}

/// Roles whose children have a place of their own in them.
const fn has_structure(role: SemanticRole) -> bool {
    matches!(
        role,
        SemanticRole::ScrollView
            | SemanticRole::Table
            | SemanticRole::Row
            | SemanticRole::Cell
            | SemanticRole::ColumnHeader
    )
}

impl AbsorbedSemantics {
    /// Notes that the node of `owner` now has the semantics of `part`, and of
    /// everything that went into `part` before.
    fn record(&mut self, owner: ElementId, part: &SemanticBuild) {
        let below = remove_rare(&mut self.parts, &part.element).unwrap_or_default();
        let mut actions = part
            .actions
            .iter()
            .fold(0, |bits, &action| bits | action_bit(action));
        let mut custom = part.state.custom_actions.to_vec();
        for inner in &below {
            actions &= !inner.actions;
            custom.retain(|id| !inner.custom.contains(id));
            self.owners.insert(inner.element, owner);
        }
        self.owners.insert(part.element, owner);
        let parts = self.parts.entry(owner).or_default();
        parts.push(AbsorbedPart {
            element: part.element,
            actions,
            custom: custom.into_boxed_slice(),
        });
        parts.extend(below);
    }
}

/// Flutter `SemanticsConfiguration.absorb`.
fn absorb(parent: &mut SemanticBuild, part: SemanticBuild) {
    let SemanticBuild {
        role,
        label,
        value,
        description,
        state: mut from,
        actions,
        ..
    } = part;
    if is_plain(parent.role) && !is_plain(role) {
        parent.role = role;
    } else if parent.role == SemanticRole::Text {
        parent.role = SemanticRole::GenericContainer;
    }
    parent.order_stands = false;
    for action in actions {
        if !parent.actions.contains(&action) {
            parent.actions.push(action);
        }
    }
    let to = &mut parent.state;
    let theirs = from.text_attributes.take();
    let theirs = theirs.as_deref();
    let mut attributes = to.text_attributes.as_deref().cloned().unwrap_or_default();
    let mut direction = to.text_direction;
    for (own, other, own_attributes, other_attributes) in [
        (
            &mut parent.label,
            label,
            &mut attributes.label,
            theirs.map(|all| &*all.label),
        ),
        (
            &mut parent.description,
            description,
            &mut attributes.hint,
            theirs.map(|all| &*all.hint),
        ),
    ] {
        if let Some(text) = other {
            append_semantic_text(
                own.get_or_insert_with(String::new),
                own_attributes,
                &mut direction,
                &text,
                from.text_direction,
                other_attributes.unwrap_or_default(),
            );
        }
    }
    to.text_direction = direction.or(from.text_direction);
    let empty = |text: &Option<String>| text.as_ref().is_none_or(String::is_empty);
    for (own, other, own_attributes, other_attributes) in [
        (
            &mut parent.value,
            value,
            &mut attributes.value,
            theirs.map(|all| &all.value),
        ),
        (
            &mut to.increased_value,
            from.increased_value.take(),
            &mut attributes.increased_value,
            theirs.map(|all| &all.increased_value),
        ),
        (
            &mut to.decreased_value,
            from.decreased_value.take(),
            &mut attributes.decreased_value,
            theirs.map(|all| &all.decreased_value),
        ),
    ] {
        if empty(own) && other.is_some() {
            *own = other;
            *own_attributes = other_attributes.cloned().unwrap_or_default();
        }
    }
    to.text_attributes = (!attributes.is_empty()).then(|| Arc::new(attributes));

    to.set_enabled_state(merge_tristate(to.enabled_state(), from.enabled_state()));
    to.checked = merge_checked_state(to.checked, from.checked);
    if let Some(selected) = merge_tristate(selected_state(to), selected_state(&from)) {
        to.has_selected_state = true;
        to.selected = selected;
    }
    to.expanded = merge_tristate(to.expanded, from.expanded);
    to.toggled = merge_tristate(to.toggled, from.toggled);
    to.set_required_state(merge_tristate(to.required_state(), from.required_state()));
    to.focusable |= from.focusable;
    to.focused |= from.focused;
    to.declared_focused = to.declared_focused.or(from.declared_focused);
    to.declared_focusable = to.declared_focusable.or(from.declared_focusable);
    to.accessibility_focus_block_type = to
        .accessibility_focus_block_type
        .merge(from.accessibility_focus_block_type);
    for action in from.blocked_user_actions.iter() {
        to.blocked_user_actions.add(action);
    }
    to.annotation_flags = to.annotation_flags.merge(from.annotation_flags);
    to.read_only |= from.read_only;
    to.editable |= from.editable;
    to.obscured |= from.obscured;
    to.multiline |= from.multiline;
    to.busy |= from.busy;
    to.invalid |= from.invalid;
    to.live_region |= from.live_region;
    to.has_implicit_scrolling |= from.has_implicit_scrolling;
    to.implicit_show_on_screen |= from.implicit_show_on_screen;
    to.implicit_focus |= from.implicit_focus;
    to.validation_result = to.validation_result.merge(from.validation_result);
    if to.input_type == SemanticsInputType::None {
        to.input_type = from.input_type;
    }
    if to.numeric_value.is_none() {
        to.numeric_value = from.numeric_value;
        to.numeric_step = from.numeric_step;
    }
    to.numeric_min = to.numeric_min.or(from.numeric_min);
    to.numeric_max = to.numeric_max.or(from.numeric_max);
    to.selection = to.selection.or(from.selection);
    to.heading_level = to.heading_level.or(from.heading_level);
    to.max_value_length = to.max_value_length.or(from.max_value_length);
    to.current_value_length = to.current_value_length.or(from.current_value_length);
    to.item_index = to.item_index.or(from.item_index);
    to.set_size = to.set_size.or(from.set_size);
    to.value_bounds_text = to.value_bounds_text.take().or(from.value_bounds_text);
    to.traversal_links = to.traversal_links.take().or(from.traversal_links);
    if to.sort_key.is_none() && to.custom_sort_key.is_none() {
        to.sort_key = from.sort_key;
        to.custom_sort_key = from.custom_sort_key;
    }
    if empty(&to.tooltip) {
        to.tooltip = from.tooltip;
    }
    if to.link_url.is_none() {
        to.link_url = from.link_url;
    }
    if let Some(controls) = &from.controls_nodes {
        SemanticState::absorb_controls_nodes(&mut to.controls_nodes, controls);
    }
    if !from.custom_actions.is_empty() {
        let mut custom = std::mem::take(&mut to.custom_actions).into_vec();
        custom.extend(from.custom_actions);
        custom.sort_unstable_by_key(|id| id.0);
        custom.dedup();
        to.custom_actions = custom.into_boxed_slice();
    }
}
