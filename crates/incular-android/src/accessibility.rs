//! The virtual views a screen reader walks through, following Flutter's
//! `AccessibilityBridge`.
//!
//! Android sees one view. It asks that view's `AccessibilityNodeProvider`
//! for the views inside it, which [`AccessibilityBridge`] describes from the
//! semantic tree. Kotlin only copies [`VirtualNode`]s and [`VirtualEvent`]s
//! into Android's own classes, so everything here runs on any system. Nodes
//! are described when Android asks for them, not on every frame.

pub mod action;
mod cursor;
mod events;
mod node;
mod packet;
mod reading;
mod speech;

pub use events::{ContentChange, VirtualEvent, VirtualEventKind, VisibleItems, encode_events};
pub use node::{
    Checked, Collection, CollectionItem, NodeAction, NodeFlags, ValueRange, VirtualNode,
};
pub use speech::{SpeechSpan, SpeechSpanKind, SpokenText};

use incular_accessibility::{
    MobileAccessibilityProjection, MobileAccessibilityUpdate, SemanticAction, SemanticActionKind,
    SemanticActionRequest, SemanticNode, SemanticNodeId, SemanticScrollAxis, TextSelection,
};
use incular_core::Rect;
use incular_mobile::{
    accessibility::{MirrorChanges, SemanticMirror, SemanticTraits},
    text_offsets::{utf8_offset, utf16_offset},
};
use incular_platform::SemanticsEvent;
use reading::Reading;
use std::sync::Arc;

/// The root of the virtual views.
pub use incular_mobile::accessibility::ROOT;

/// Scroll positions Android cannot count in are cut to these.
const ENDLESS_EXTENT: f64 = 100_000.;
const ENDLESS_POSITION: f64 = 70_000.;

/// What Android sends along with an action.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ActionArguments {
    /// UTF-16 offsets of `ACTION_SET_SELECTION`.
    pub selection: Option<[i32; 2]>,
    /// How far a caret action moves.
    pub granularity: i32,
    /// Whether the caret action selects what it passes.
    pub extend_selection: bool,
    /// The new text of `ACTION_SET_TEXT`.
    pub text: Option<String>,
}

/// What follows from an action.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Performed {
    /// What Android hears from `performAction`.
    pub handled: bool,
    /// What the app's semantics should do.
    pub request: Option<SemanticActionRequest>,
    pub events: Vec<VirtualEvent>,
}

/// One view's screen reader state.
#[derive(Default)]
pub struct AccessibilityBridge {
    projection: Option<MobileAccessibilityProjection>,
    tree: SemanticMirror,
    density: f32,
    /// The view's size in physical pixels.
    size: [i32; 2],
    accessibility_focus: Option<i32>,
    input_focus: Option<i32>,
    announced_input_focus: Option<i32>,
    hovered: Option<i32>,
    closed_platform_views: Vec<u64>,
    /// The language of nodes that name none.
    locale: Option<String>,
    in_use: bool,
}

impl AccessibilityBridge {
    #[must_use]
    pub fn new() -> Self {
        Self {
            density: 1.,
            ..Self::default()
        }
    }

    /// Follows `AccessibilityManager.isEnabled`.
    pub fn set_enabled(&mut self, enabled: bool) {
        if enabled == self.projection.is_some() {
            return;
        }
        *self = Self {
            projection: enabled
                .then(|| MobileAccessibilityProjection::new().with_masked_passwords()),
            density: self.density,
            size: self.size,
            locale: self.locale.take(),
            ..Self::new()
        };
    }

    #[must_use]
    pub const fn is_enabled(&self) -> bool {
        self.projection.is_some()
    }

    /// Whether something reads the views, not only listens to events.
    #[must_use]
    pub const fn is_in_use(&self) -> bool {
        self.in_use
    }

    /// Touch exploration ended, which TalkBack turns on.
    pub fn stop_reading(&mut self) -> Vec<VirtualEvent> {
        self.in_use = false;
        self.hover_out()
    }

    /// Sets the view's size in physical pixels and the pixels per logical
    /// pixel.
    pub const fn set_metrics(&mut self, size: [i32; 2], density: f32) {
        self.size = size;
        self.density = density;
    }

    /// Sets the app's language, a BCP-47 tag.
    pub fn set_locale(&mut self, locale: String) {
        self.locale = Some(locale);
    }

    /// The projection to bring up to date before [`Self::apply`].
    pub const fn projection(&mut self) -> Option<&mut MobileAccessibilityProjection> {
        self.projection.as_mut()
    }

    /// Takes over what changed in the semantic tree, and reports what a
    /// screen reader should hear about it.
    pub fn apply(&mut self, update: MobileAccessibilityUpdate) -> Vec<VirtualEvent> {
        let MirrorChanges {
            changed,
            removed,
            removed_platform_views,
            shown_route,
        } = self.tree.apply(update);
        self.closed_platform_views.extend(removed_platform_views);
        for (id, _) in &changed {
            let Some(node) = self.tree.node(*id).filter(|node| !node.state.hidden) else {
                continue;
            };
            if node.has_input_focus() {
                self.input_focus = Some(*id);
            } else if self.input_focus == Some(*id) {
                self.input_focus = None;
            }
        }

        let mut events = Vec::new();
        if let Some(route) = shown_route {
            let label = |node: &SemanticNode| node.label.clone().filter(|label| !label.is_empty());
            let name = self.tree.route_name(route, &label);
            events.push(VirtualEvent {
                node: route,
                kind: VirtualEventKind::PaneTitle(name.unwrap_or_else(|| " ".to_owned())),
            });
        }
        for id in removed {
            self.forget(id, &mut events);
        }
        events.push(VirtualEvent {
            node: ROOT,
            kind: VirtualEventKind::ContentChanged(ContentChange::Subtree),
        });
        for (id, old) in changed {
            self.report_change(id, old.as_deref(), &mut events);
        }
        if self.input_focus.is_none() {
            self.announced_input_focus = None;
        }
        events
    }

    /// Takes the native views that lost their node: the widget is gone, or a
    /// dialog covers it.
    pub fn take_closed_platform_views(&mut self) -> Vec<u64> {
        std::mem::take(&mut self.closed_platform_views)
    }

    /// Words an event a widget sent for the screen reader.
    #[must_use]
    pub fn report(
        &self,
        node: Option<SemanticNodeId>,
        event: SemanticsEvent,
    ) -> Option<VirtualEvent> {
        let projection = self.projection.as_ref()?;
        let of_node = |kind| {
            let node = projection
                .native_node_id(node?)
                .and_then(SemanticMirror::id)?;
            Some(VirtualEvent { node, kind })
        };
        let of_view = |kind| Some(VirtualEvent { node: ROOT, kind });
        match event {
            SemanticsEvent::Tap => of_node(VirtualEventKind::Clicked),
            SemanticsEvent::LongPress => of_node(VirtualEventKind::LongClicked),
            SemanticsEvent::Focus => of_node(VirtualEventKind::InputFocused),
            SemanticsEvent::Tooltip(text) => of_view(VirtualEventKind::TooltipShown(text)),
            SemanticsEvent::Announce(announcement) => {
                of_view(VirtualEventKind::Announced(announcement.message))
            }
            SemanticsEvent::Custom(_) => None,
        }
    }

    fn forget(&mut self, id: i32, events: &mut Vec<VirtualEvent>) {
        if self.accessibility_focus == Some(id) {
            self.accessibility_focus = None;
            events.push(VirtualEvent {
                node: id,
                kind: VirtualEventKind::AccessibilityFocusCleared,
            });
        }
        for held in [&mut self.input_focus, &mut self.hovered] {
            if *held == Some(id) {
                *held = None;
            }
        }
    }

    fn report_change(
        &mut self,
        id: i32,
        old: Option<&SemanticNode>,
        events: &mut Vec<VirtualEvent>,
    ) {
        let Some(node) = self.tree.get(id).map(|node| node.semantic.clone()) else {
            return;
        };
        if node.state.hidden {
            return;
        }
        let mut report = |kind| events.push(VirtualEvent { node: id, kind });
        if let Some(old) = old
            && let Some(scrolled) = self.scrolled(id, &node, old)
        {
            report(scrolled);
        }
        if node.state.live_region
            && node.label.is_some()
            && old.is_none_or(|old| old.label != node.label)
        {
            report(VirtualEventKind::ContentChanged(ContentChange::Subtree));
        }
        if let Some(old) = old {
            if (old.state.checked, old.state.toggled) != (node.state.checked, node.state.toggled) {
                report(VirtualEventKind::ContentChanged(ContentChange::Checked));
            }
            if old.state.expanded != node.state.expanded {
                report(VirtualEventKind::ContentChanged(ContentChange::Expanded));
            }
            if self.accessibility_focus == Some(id) && node.state.selected && !old.state.selected {
                report(VirtualEventKind::Selected {
                    label: node.label.clone(),
                });
            }
        }
        if self.input_focus != Some(id) {
            return;
        }
        if self.announced_input_focus != Some(id) {
            self.announced_input_focus = Some(id);
            report(VirtualEventKind::InputFocused);
        }
        // While the reader is on another node, typing stays silent.
        if let Some(old) = old
            && old.is_text_field()
            && node.is_text_field()
            && self.accessibility_focus.is_none_or(|focus| focus == id)
        {
            let after = node.value.as_deref().unwrap_or_default();
            let before = old.value.as_deref().unwrap_or_default();
            if let Some(changed) = events::text_change(before, after) {
                report(changed);
            }
            let selection = node.text_selection();
            if old.text_selection() != selection {
                let [base, extent] = selection.unwrap_or([-1; 2]);
                report(VirtualEventKind::TextSelectionChanged {
                    text: after.to_owned(),
                    base,
                    extent,
                });
            }
        }
    }

    fn scrolled(
        &self,
        id: i32,
        node: &SemanticNode,
        old: &SemanticNode,
    ) -> Option<VirtualEventKind> {
        let metrics = node.state.scroll_metrics?;
        if old.state.scroll_metrics?.offset == metrics.offset {
            return None;
        }
        let mut position = metrics.offset;
        let mut maximum = metrics.maximum;
        if maximum.is_infinite() {
            maximum = ENDLESS_EXTENT;
            position = position.min(ENDLESS_POSITION);
        }
        if metrics.minimum.is_infinite() {
            maximum += ENDLESS_EXTENT;
            position = position.max(-ENDLESS_POSITION) + ENDLESS_EXTENT;
        } else {
            maximum -= metrics.minimum;
            position -= metrics.minimum;
        }
        let items = metrics.child_count.filter(|&count| count > 0).map(|count| {
            let first = metrics.first_visible_index.unwrap_or(0);
            let shown = self
                .tree
                .children(id)
                .iter()
                .filter(|&&child| {
                    self.tree
                        .node(child)
                        .is_some_and(|child| !child.state.hidden)
                })
                .count();
            VisibleItems {
                count,
                first,
                last: (first + shown).saturating_sub(1),
            }
        });
        Some(VirtualEventKind::Scrolled {
            horizontal: metrics.axis == SemanticScrollAxis::Horizontal,
            position: position as i32,
            maximum: maximum as i32,
            items,
        })
    }

    fn edges(&self, bounds: Rect) -> [i32; 4] {
        let pixels = |value: f32| (value * self.density).round() as i32;
        let Rect { origin, size } = bounds;
        [
            pixels(origin.x),
            pixels(origin.y),
            pixels(origin.x + size.width),
            pixels(origin.y + size.height),
        ]
    }

    /// Describes the view `id` for `createAccessibilityNodeInfo`, which only
    /// something that reads the views calls.
    pub fn describe(&mut self, id: i32) -> Option<VirtualNode> {
        if self.projection.is_none() || self.tree.is_empty() {
            return None;
        }
        self.in_use = true;
        let children = self
            .tree
            .children(id)
            .iter()
            .copied()
            .filter(|&child| {
                self.tree
                    .node(child)
                    .is_some_and(|child| !child.state.hidden)
            })
            .collect();
        let view = [0, 0, self.size[0], self.size[1]];
        if id == ROOT {
            return Some(VirtualNode::plain(ROOT, view, children));
        }
        let entry = self.tree.get(id)?;
        let mut described = VirtualNode::plain(id, self.edges(entry.semantic.bounds), children);
        described.parent = Some(entry.parent);
        described.parent_bounds = self
            .tree
            .node(entry.parent)
            .map_or(view, |parent| self.edges(parent.bounds));
        let siblings = self.tree.children(entry.parent);
        let index = siblings.iter().position(|&sibling| sibling == id);
        described.traversal_after = index
            .and_then(|index| index.checked_sub(1))
            .map(|index| siblings[index]);
        described.platform_view = entry.semantic.state.platform_view_id;
        described.describe(&entry.semantic, self.locale.as_deref());

        let read = self.accessibility_focus == Some(id);
        described.flags |= NodeFlags::FOCUSED.when(self.input_focus == Some(id))
            | NodeFlags::ACCESSIBILITY_FOCUSED.when(read)
            // Reads what is typed into the field the reader is on.
            | NodeFlags::LIVE_REGION.when(read && entry.semantic.is_text_field());
        described.actions.push(NodeAction {
            id: if read {
                action::CLEAR_ACCESSIBILITY_FOCUS
            } else {
                action::ACCESSIBILITY_FOCUS
            },
            label: None,
        });
        described.collection = self.collection(id).map(|(count, sideways)| {
            let (rows, columns) = if sideways { (1, count) } else { (count, 1) };
            Collection { rows, columns }
        });
        if let Some((_, sideways)) = self.collection(entry.parent)
            && self
                .tree
                .node(entry.parent)
                .is_some_and(|parent| parent.state.has_implicit_scrolling)
            && let Some(index) = index
        {
            let (row, column) = if sideways { (0, index) } else { (index, 0) };
            described.collection_item = Some(CollectionItem {
                row,
                column,
                heading: entry.semantic.is_header(),
            });
        }
        if let Some(table) = entry.semantic.state.table.as_deref() {
            if let (Some(rows), Some(columns)) = (table.rows, table.columns) {
                described.collection = Some(Collection { rows, columns });
            }
            if let (Some(row), Some(column)) = (table.row, table.column) {
                described.collection_item = Some(CollectionItem {
                    row,
                    column,
                    heading: entry.semantic.role == incular_accessibility::Role::ColumnHeader,
                });
            }
        }
        Some(described)
    }

    /// How many items a list has, and whether it scrolls sideways. A list
    /// around the one being read keeps quiet, so entering a nested list does
    /// not announce both.
    fn collection(&self, id: i32) -> Option<(usize, bool)> {
        let node = self.tree.node(id)?;
        let count = node
            .state
            .scroll_metrics?
            .child_count
            .filter(|&count| count > 1)?;
        let mut above = self.accessibility_focus;
        let mut in_a_list = false;
        while let Some(parent) = above.and_then(|id| Some(self.tree.get(id)?.parent)) {
            if parent == id {
                return Some((count, node.scrolls_sideways()));
            }
            in_a_list |= self
                .tree
                .node(parent)
                .is_some_and(|parent| parent.state.has_implicit_scrolling);
            above = Some(parent);
        }
        (!in_a_list).then(|| (count, node.scrolls_sideways()))
    }

    /// The view that has the input focus or the reader's focus.
    #[must_use]
    pub fn find_focus(&self, input: bool) -> Option<i32> {
        if input {
            // Flutter answers with the reader's focus when there is none.
            self.input_focus.or(self.accessibility_focus)
        } else {
            self.accessibility_focus
        }
    }

    /// Whether a finger exploring the screen stops at `node`.
    #[must_use]
    pub fn is_explored(node: &SemanticNode) -> bool {
        !node.state.hidden && node.is_focusable()
    }

    /// The exploring finger is over `node`, one that [`Self::is_explored`].
    pub fn hover(&mut self, node: Option<SemanticNodeId>) -> Vec<VirtualEvent> {
        let id = node
            .and_then(|node| self.projection.as_ref()?.native_node_id(node))
            .and_then(SemanticMirror::id);
        if id == self.hovered {
            return Vec::new();
        }
        let left = std::mem::replace(&mut self.hovered, id);
        [
            (id, VirtualEventKind::HoverEntered),
            (left, VirtualEventKind::HoverExited),
        ]
        .into_iter()
        .filter_map(|(node, kind)| Some(VirtualEvent { node: node?, kind }))
        .collect()
    }

    /// The exploring finger left the screen.
    pub fn hover_out(&mut self) -> Vec<VirtualEvent> {
        self.hover(None)
    }

    /// Runs one of Android's actions on the view `id`.
    pub fn perform(&mut self, id: i32, action: i32, arguments: &ActionArguments) -> Performed {
        let Some(node) = self.tree.get(id).map(|node| node.semantic.clone()) else {
            return Performed::default();
        };
        match action {
            action::ACCESSIBILITY_FOCUS => self.take_accessibility_focus(id, &node),
            action::CLEAR_ACCESSIBILITY_FOCUS => {
                if self.accessibility_focus == Some(id) {
                    self.accessibility_focus = None;
                }
                Performed {
                    handled: true,
                    request: self.request(id, SemanticAction::DidLoseAccessibilityFocus),
                    events: vec![VirtualEvent {
                        node: id,
                        kind: VirtualEventKind::AccessibilityFocusCleared,
                    }],
                }
            }
            action::NEXT_AT_GRANULARITY => self.move_caret(id, &node, arguments, true),
            action::PREVIOUS_AT_GRANULARITY => self.move_caret(id, &node, arguments, false),
            action::SET_SELECTION => self.set_selection(id, &node, arguments.selection),
            action::SET_TEXT => {
                let text = arguments.text.clone().unwrap_or_default();
                let request = self.request(id, SemanticAction::SetText(text.clone()));
                if request.is_some() {
                    self.tree.edit(id, |node| node.value = Some(text));
                }
                Performed::from(request)
            }
            action::SCROLL_FORWARD | action::SCROLL_BACKWARD => {
                self.step(id, &node, action == action::SCROLL_FORWARD)
            }
            _ => {
                let action = match action {
                    // A slider without a tap action still reports a click.
                    action::CLICK
                        if node.is_slider() && !node.does(SemanticActionKind::Activate) =>
                    {
                        return Performed {
                            handled: true,
                            ..Performed::default()
                        };
                    }
                    action::CLICK => SemanticAction::Activate,
                    action::LONG_CLICK => SemanticAction::LongPress,
                    action::SHOW_ON_SCREEN => SemanticAction::ShowOnScreen,
                    action::COPY => SemanticAction::Copy,
                    action::CUT => SemanticAction::Cut,
                    action::PASTE => SemanticAction::Paste,
                    action::DISMISS => SemanticAction::Dismiss,
                    action::EXPAND => SemanticAction::Expand,
                    action::COLLAPSE => SemanticAction::Collapse,
                    _ => match action::custom_id(action) {
                        Some(custom) => SemanticAction::Custom(custom),
                        None => return Performed::default(),
                    },
                };
                Performed::from(self.request(id, action))
            }
        }
    }

    /// The action for the app, if its live node still supports it.
    fn request(&mut self, id: i32, action: SemanticAction) -> Option<SemanticActionRequest> {
        self.projection
            .as_mut()?
            .translate_action(u64::try_from(id).ok()?, action)
    }

    fn take_accessibility_focus(&mut self, id: i32, node: &SemanticNode) -> Performed {
        self.accessibility_focus = Some(id);
        let mut events = vec![VirtualEvent {
            node: id,
            kind: VirtualEventKind::AccessibilityFocused,
        }];
        if node.is_adjustable() {
            // Makes TalkBack say how to adjust it.
            events.push(VirtualEvent {
                node: id,
                kind: VirtualEventKind::Selected { label: None },
            });
        }
        Performed {
            handled: true,
            request: self.request(id, SemanticAction::DidGainAccessibilityFocus),
            events,
        }
    }

    /// Scrolls a view one step, or adjusts a slider.
    fn step(&mut self, id: i32, node: &SemanticNode, forward: bool) -> Performed {
        let actions = if forward {
            [
                SemanticAction::ScrollUp,
                SemanticAction::ScrollLeft,
                SemanticAction::ScrollForward,
                SemanticAction::Increment,
            ]
        } else {
            [
                SemanticAction::ScrollDown,
                SemanticAction::ScrollRight,
                SemanticAction::ScrollBackward,
                SemanticAction::Decrement,
            ]
        };
        let Some(action) = actions.into_iter().find(|action| node.does(action.kind())) else {
            return Performed::default();
        };
        let mut performed = Performed::from(self.request(id, action));
        let adjusted = self
            .projection
            .as_mut()
            .and_then(MobileAccessibilityProjection::take_optimistic_update);
        for node in adjusted.into_iter().flat_map(|update| update.nodes) {
            self.tree
                .edit(id, |entry| *entry = Arc::unwrap_or_clone(node.semantic));
        }
        if performed.handled && node.is_adjustable() {
            performed.events.push(VirtualEvent {
                node: id,
                kind: VirtualEventKind::Selected { label: None },
            });
        }
        performed
    }

    fn set_selection(
        &mut self,
        id: i32,
        node: &SemanticNode,
        selection: Option<[i32; 2]>,
    ) -> Performed {
        let value = node.value.as_deref().unwrap_or_default();
        let offset = |utf16: i32| utf8_offset(value, usize::try_from(utf16).unwrap_or(0));
        let selection = match selection {
            Some([base, extent]) => TextSelection {
                base: offset(base),
                extent: offset(extent),
            },
            // Without a range, the selection collapses to its end.
            None => {
                let extent = node.state.selection.map_or(0, |selection| selection.extent);
                TextSelection {
                    base: extent,
                    extent,
                }
            }
        };
        let TextSelection { base, extent } = selection;
        let request = self.request(id, SemanticAction::SetSelection { base, extent });
        if request.is_some() {
            self.tree
                .edit(id, |node| node.state.selection = Some(selection));
        }
        Performed::from(request)
    }

    fn move_caret(
        &mut self,
        id: i32,
        node: &SemanticNode,
        arguments: &ActionArguments,
        forward: bool,
    ) -> Performed {
        let extend = arguments.extend_selection;
        let mut events = Vec::new();
        if let Some(selection) = node.state.selection {
            let value = node.value.as_deref().unwrap_or_default();
            let caret = cursor::predict(
                value,
                utf16_offset(value, selection.extent),
                arguments.granularity,
                forward,
            );
            let extent = utf8_offset(value, caret);
            let moved = TextSelection {
                base: if extend { selection.base } else { extent },
                extent,
            };
            if moved != selection {
                self.tree
                    .edit(id, |node| node.state.selection = Some(moved));
                let [base, extent] = self
                    .tree
                    .node(id)
                    .and_then(SemanticTraits::text_selection)
                    .unwrap_or([-1; 2]);
                events.push(VirtualEvent {
                    node: id,
                    kind: VirtualEventKind::TextSelectionChanged {
                        text: value.to_owned(),
                        base,
                        extent,
                    },
                });
            }
        }
        let action = match (arguments.granularity, forward) {
            (action::BY_CHARACTER, true) => SemanticAction::MoveCursorForwardByCharacter {
                extend_selection: extend,
            },
            (action::BY_CHARACTER, false) => SemanticAction::MoveCursorBackwardByCharacter {
                extend_selection: extend,
            },
            (action::BY_WORD, true) => SemanticAction::MoveCursorForwardByWord {
                extend_selection: extend,
            },
            (action::BY_WORD, false) => SemanticAction::MoveCursorBackwardByWord {
                extend_selection: extend,
            },
            // The predicted move is all a reader gets for lines and pages.
            (action::BY_LINE | action::BY_PARAGRAPH | action::BY_PAGE, _) => {
                return Performed {
                    handled: true,
                    events,
                    ..Performed::default()
                };
            }
            _ => return Performed::default(),
        };
        Performed {
            events,
            ..Performed::from(self.request(id, action))
        }
    }
}

impl From<Option<SemanticActionRequest>> for Performed {
    fn from(request: Option<SemanticActionRequest>) -> Self {
        Self {
            handled: request.is_some(),
            request,
            ..Self::default()
        }
    }
}
