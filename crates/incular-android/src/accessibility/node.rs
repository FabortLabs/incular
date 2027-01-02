//! One virtual view as an `AccessibilityNodeInfo`, following Flutter's
//! `BaseRoleConfigurator` and the configurators of single roles.

use super::{action, packet::Packet, reading::Reading, speech::SpokenText};
use incular_accessibility::{
    CheckedState, Role, SemanticActionKind, SemanticAnnotationFlag, SemanticNode,
};
use incular_mobile::accessibility::SemanticTraits;
use std::ops::{BitOr, BitOrAssign};

/// The properties of a [`VirtualNode`] that are either true or false.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NodeFlags(i32);

impl NodeFlags {
    pub const IMPORTANT: Self = Self(1);
    pub const ENABLED: Self = Self(1 << 1);
    pub const FOCUSABLE: Self = Self(1 << 2);
    pub const FOCUSED: Self = Self(1 << 3);
    pub const ACCESSIBILITY_FOCUSED: Self = Self(1 << 4);
    pub const CLICKABLE: Self = Self(1 << 5);
    pub const LONG_CLICKABLE: Self = Self(1 << 6);
    pub const DISMISSABLE: Self = Self(1 << 7);
    pub const SCROLLABLE: Self = Self(1 << 8);
    pub const SELECTED: Self = Self(1 << 9);
    pub const HEADING: Self = Self(1 << 10);
    pub const LIVE_REGION: Self = Self(1 << 11);
    pub const PASSWORD: Self = Self(1 << 12);
    pub const EDITABLE: Self = Self(1 << 13);
    pub const CAN_OPEN_POPUP: Self = Self(1 << 14);

    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    pub(super) const fn when(self, condition: bool) -> Self {
        if condition { self } else { Self(0) }
    }
}

impl BitOr for NodeFlags {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

impl BitOrAssign for NodeFlags {
    fn bitor_assign(&mut self, other: Self) {
        self.0 |= other.0;
    }
}

/// Whether a checkable view is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Checked {
    Off,
    On,
    Partly,
}

/// How far a slider or a progress bar is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ValueRange {
    Known {
        minimum: f32,
        maximum: f32,
        current: f32,
    },
    /// Its value is not a number.
    Unknown,
}

/// An action a screen reader offers, with the words that describe it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeAction {
    pub id: i32,
    pub label: Option<String>,
}

/// The rows and columns of a list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Collection {
    pub rows: usize,
    pub columns: usize,
}

/// Where an item is in its list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CollectionItem {
    pub row: usize,
    pub column: usize,
    pub heading: bool,
}

/// What Kotlin needs to fill an `AccessibilityNodeInfo`.
#[derive(Clone, Debug, PartialEq)]
pub struct VirtualNode {
    pub id: i32,
    /// `None` hangs it on the Android view itself.
    pub parent: Option<i32>,
    /// The sibling a reader leaves for this one.
    pub traversal_after: Option<i32>,
    /// Edges in physical pixels of the view: left, top, right, bottom.
    pub bounds: [i32; 4],
    pub parent_bounds: [i32; 4],
    pub children: Vec<i32>,
    /// The native view that fills this one, and is its child.
    pub platform_view: Option<u64>,
    pub class_name: &'static str,
    pub flags: NodeFlags,
    pub checked: Option<Checked>,
    pub expanded: Option<bool>,
    pub actions: Vec<NodeAction>,
    /// The text of a field; other views speak their description.
    pub text: Option<SpokenText>,
    pub hint: Option<SpokenText>,
    pub description: Option<SpokenText>,
    pub tooltip: Option<String>,
    /// UTF-16 offsets into the text.
    pub text_selection: Option<[i32; 2]>,
    pub movement_granularities: i32,
    pub maximum_text_length: Option<usize>,
    pub collection: Option<Collection>,
    pub collection_item: Option<CollectionItem>,
    pub range: Option<ValueRange>,
    /// The name tests find it by.
    pub identifier: Option<String>,
}

impl VirtualNode {
    /// A plain view: the root of the virtual tree is one.
    pub(super) fn plain(id: i32, bounds: [i32; 4], children: Vec<i32>) -> Self {
        Self {
            id,
            parent: None,
            traversal_after: None,
            bounds,
            parent_bounds: [0; 4],
            children,
            platform_view: None,
            class_name: "android.view.View",
            flags: NodeFlags::ENABLED,
            checked: None,
            expanded: None,
            actions: Vec::new(),
            text: None,
            hint: None,
            description: None,
            tooltip: None,
            text_selection: None,
            movement_granularities: 0,
            maximum_text_length: None,
            collection: None,
            collection_item: None,
            range: None,
            identifier: None,
        }
    }

    fn act(&mut self, id: i32) {
        self.act_named(id, None);
    }

    fn act_named(&mut self, id: i32, label: Option<String>) {
        if !self.actions.iter().any(|action| action.id == id) {
            self.actions.push(NodeAction { id, label });
        }
    }

    /// Fills in what `node` says about itself, whatever has the focus.
    pub(super) fn describe(&mut self, node: &SemanticNode, locale: Option<&str>) {
        self.describe_state(node);
        self.describe_presses(node);
        self.describe_editing(node);
        self.describe_scrolling(node);
        self.describe_words(node, locale);
        self.class_name = class_name(node);
        self.range = value_range(node);
    }

    fn describe_state(&mut self, node: &SemanticNode) {
        let state = &node.state;
        let scopes_route = node.flag(SemanticAnnotationFlag::ScopesRoute);
        let important =
            !scopes_route && (!node.actions.is_empty() || node.description(None).is_some());
        self.flags = NodeFlags::IMPORTANT.when(important)
            | NodeFlags::ENABLED.when(state.enabled_state() != Some(false))
            | NodeFlags::FOCUSABLE.when(node.is_focusable())
            | NodeFlags::SELECTED.when(state.selected)
            | NodeFlags::HEADING.when(
                node.role == Role::Heading || state.heading_level.is_some_and(|level| level > 0),
            )
            | NodeFlags::LIVE_REGION.when(state.live_region)
            | NodeFlags::CAN_OPEN_POPUP.when(node.role == Role::Menu);
        self.checked = match (state.checked, state.toggled) {
            (Some(CheckedState::Indeterminate), _) => Some(Checked::Partly),
            (Some(checked), _) => Some(on_or_off(checked.is_checked())),
            (None, Some(toggled)) => Some(on_or_off(toggled)),
            (None, None) => None,
        };
        self.expanded = state.expanded;
        self.identifier.clone_from(&state.identifier);
    }

    fn describe_presses(&mut self, node: &SemanticNode) {
        for (kind, id, flag) in [
            (
                SemanticActionKind::Activate,
                action::CLICK,
                NodeFlags::CLICKABLE,
            ),
            (
                SemanticActionKind::LongPress,
                action::LONG_CLICK,
                NodeFlags::LONG_CLICKABLE,
            ),
        ] {
            if node.does(kind) {
                let hint = node
                    .custom_actions()
                    .find(|(_, action)| action.action() == Some(kind))
                    .and_then(|(_, action)| action.hint().map(str::to_owned));
                self.act_named(id, hint);
                self.flags |= flag;
            }
        }
        // TalkBack skips sliders it cannot click.
        if node.is_slider() {
            self.act(action::CLICK);
            self.flags |= NodeFlags::CLICKABLE;
        }
        if node.does(SemanticActionKind::Dismiss) {
            self.act(action::DISMISS);
            self.flags |= NodeFlags::DISMISSABLE;
        }
        if node.state.expanded.is_some() {
            if node.does(SemanticActionKind::Expand) {
                self.act(action::EXPAND);
            }
            if node.does(SemanticActionKind::Collapse) {
                self.act(action::COLLAPSE);
            }
        }
        for (id, custom) in node.custom_actions() {
            if let (Some(id), Some(label)) = (action::custom(id), custom.label()) {
                self.act_named(id, Some(label.to_owned()));
            }
        }
    }

    fn describe_editing(&mut self, node: &SemanticNode) {
        for (kind, id) in [
            (SemanticActionKind::SetSelection, action::SET_SELECTION),
            (SemanticActionKind::Copy, action::COPY),
            (SemanticActionKind::Cut, action::CUT),
            (SemanticActionKind::Paste, action::PASTE),
            (SemanticActionKind::SetText, action::SET_TEXT),
        ] {
            if node.does(kind) {
                self.act(id);
            }
        }
        if !node.is_text_field() {
            return;
        }
        let state = &node.state;
        self.flags |=
            NodeFlags::PASSWORD.when(state.obscured) | NodeFlags::EDITABLE.when(!state.read_only);
        self.text_selection = node.text_selection();
        for (kind, id, granularity) in [
            (
                SemanticActionKind::MoveCursorForwardByCharacter,
                action::NEXT_AT_GRANULARITY,
                action::BY_CHARACTER,
            ),
            (
                SemanticActionKind::MoveCursorBackwardByCharacter,
                action::PREVIOUS_AT_GRANULARITY,
                action::BY_CHARACTER,
            ),
            (
                SemanticActionKind::MoveCursorForwardByWord,
                action::NEXT_AT_GRANULARITY,
                action::BY_WORD,
            ),
            (
                SemanticActionKind::MoveCursorBackwardByWord,
                action::PREVIOUS_AT_GRANULARITY,
                action::BY_WORD,
            ),
        ] {
            if node.does(kind) {
                self.act(id);
                self.movement_granularities |= granularity;
            }
        }
        // Android counts UTF-16 units, the limit counts characters.
        self.maximum_text_length = state.max_value_length.map(|maximum| {
            let length = node
                .value
                .as_deref()
                .unwrap_or_default()
                .encode_utf16()
                .count();
            (length + maximum).saturating_sub(state.current_value_length.unwrap_or(length))
        });
    }

    fn describe_scrolling(&mut self, node: &SemanticNode) {
        let forward = [
            SemanticActionKind::ScrollLeft,
            SemanticActionKind::ScrollUp,
            SemanticActionKind::ScrollForward,
        ]
        .iter()
        .any(|&kind| node.does(kind));
        let backward = [
            SemanticActionKind::ScrollRight,
            SemanticActionKind::ScrollDown,
            SemanticActionKind::ScrollBackward,
        ]
        .iter()
        .any(|&kind| node.does(kind));
        self.flags |= NodeFlags::SCROLLABLE.when(forward || backward);
        if forward || node.does(SemanticActionKind::Increment) {
            self.act(action::SCROLL_FORWARD);
        }
        if backward || node.does(SemanticActionKind::Decrement) {
            self.act(action::SCROLL_BACKWARD);
        }
    }

    fn describe_words(&mut self, node: &SemanticNode, locale: Option<&str>) {
        self.tooltip.clone_from(&node.state.tooltip);
        if node.is_text_field() {
            self.text = Some(node.spoken_value(locale));
            self.hint = SpokenText::join([node.spoken_label(locale), node.spoken_hint(locale)]);
        } else if !node.flag(SemanticAnnotationFlag::ScopesRoute) {
            self.description = node.description(locale);
        }
        if node.description(locale).is_none() {
            self.description = node.state.tooltip.as_deref().map(SpokenText::plain);
        }
    }

    /// The view as Kotlin's `AccessibilityBridge` reads it.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut packet = Packet::default();
        packet.int(self.id);
        packet.int(self.parent.unwrap_or(-1));
        packet.int(self.traversal_after.unwrap_or(-1));
        for edge in self.bounds.into_iter().chain(self.parent_bounds) {
            packet.int(edge);
        }
        packet.count(self.children.len());
        for &child in &self.children {
            packet.int(child);
        }
        packet.long(self.platform_view.map_or(-1, u64::cast_signed));
        packet.text(Some(self.class_name));
        packet.int(self.flags.0);
        packet.int(match self.checked {
            None => -1,
            Some(Checked::Off) => 0,
            Some(Checked::On) => 1,
            Some(Checked::Partly) => 2,
        });
        packet.int(self.expanded.map_or(-1, i32::from));
        packet.count(self.actions.len());
        for action in &self.actions {
            packet.int(action.id);
            packet.text(action.label.as_deref());
        }
        SpokenText::encode(self.text.as_ref(), &mut packet);
        SpokenText::encode(self.hint.as_ref(), &mut packet);
        SpokenText::encode(self.description.as_ref(), &mut packet);
        packet.text(self.tooltip.as_deref());
        for offset in self.text_selection.unwrap_or([-1; 2]) {
            packet.int(offset);
        }
        packet.int(self.movement_granularities);
        match self.maximum_text_length {
            Some(length) => packet.count(length),
            None => packet.int(-1),
        }
        let collection = self.collection.map(|list| (list.rows, list.columns));
        let (rows, columns) = collection.unwrap_or((0, 0));
        packet.count(rows);
        packet.count(columns);
        match self.collection_item {
            Some(item) => {
                packet.count(item.row);
                packet.count(item.column);
                packet.int(i32::from(item.heading));
            }
            None => (0..3).for_each(|_| packet.int(-1)),
        }
        match self.range {
            None => packet.int(0),
            Some(ValueRange::Known {
                minimum,
                maximum,
                current,
            }) => {
                packet.int(1);
                packet.float(minimum);
                packet.float(maximum);
                packet.float(current);
            }
            Some(ValueRange::Unknown) => packet.int(2),
        }
        packet.text(self.identifier.as_deref());
        packet.into_bytes()
    }
}

const fn on_or_off(on: bool) -> Checked {
    if on { Checked::On } else { Checked::Off }
}

/// The Android widget a reader announces: the last match wins, as in
/// Flutter, so the role outranks every flag.
fn class_name(node: &SemanticNode) -> &'static str {
    let state = &node.state;
    match node.role {
        Role::ProgressBar => return "android.widget.ProgressBar",
        Role::Slider => return "android.widget.SeekBar",
        Role::Menu => return "android.widget.Spinner",
        Role::List | Role::Tree => return "android.widget.ListView",
        Role::RadioGroup => return "android.widget.RadioGroup",
        Role::MenuItem | Role::MenuItemCheckbox | Role::MenuItemRadio => {
            return "android.view.MenuItem";
        }
        _ => {}
    }
    if state.toggled.is_some() || node.role == Role::Switch {
        return "android.widget.Switch";
    }
    if state.checked.is_some() {
        let is_radio =
            node.role == Role::Radio || node.flag(SemanticAnnotationFlag::MutuallyExclusiveGroup);
        return if is_radio {
            "android.widget.RadioButton"
        } else {
            "android.widget.CheckBox"
        };
    }
    if state.has_implicit_scrolling && node.scrolls_sideways() {
        return "android.widget.HorizontalScrollView";
    }
    let scrolls_down =
        node.does(SemanticActionKind::ScrollUp) || node.does(SemanticActionKind::ScrollDown);
    if state.has_implicit_scrolling && scrolls_down {
        return "android.widget.ScrollView";
    }
    if node.is_adjustable() {
        return "android.widget.SeekBar";
    }
    if node.is_image() {
        return "android.widget.ImageView";
    }
    if node.is_button() {
        return "android.widget.Button";
    }
    if node.is_text_field() && !state.read_only {
        return "android.widget.EditText";
    }
    "android.view.View"
}

/// The value of a slider or progress bar. A percentage of known bounds is a
/// place between them.
fn value_range(node: &SemanticNode) -> Option<ValueRange> {
    if !matches!(node.role, Role::ProgressBar | Role::Slider) {
        return None;
    }
    let state = &node.state;
    let text = state.value_bounds_text.as_deref();
    let bound = |text: Option<&String>, number: Option<f64>| {
        text.and_then(|text| text.parse().ok())
            .or(number.map(|number| number as f32))
    };
    let minimum = bound(text.and_then(|text| text.min.as_ref()), state.numeric_min);
    let maximum = bound(text.and_then(|text| text.max.as_ref()), state.numeric_max);
    let known = |current: f32| ValueRange::Known {
        minimum: minimum.unwrap_or(f32::NEG_INFINITY),
        maximum: maximum.unwrap_or(f32::INFINITY),
        current,
    };
    let Some(value) = node.value.as_deref() else {
        return state.numeric_value.map(|value| known(value as f32));
    };
    let percentage = value
        .strip_suffix('%')
        .filter(|_| node.role == Role::Slider);
    let current = match (percentage, minimum, maximum) {
        (Some(percent), Some(minimum), Some(maximum)) => percent
            .parse::<f32>()
            .map(|percent| percent / 100. * (maximum - minimum) + minimum),
        (Some(percent), ..) => percent.parse(),
        (None, ..) => value.parse(),
    };
    Some(current.map_or(ValueRange::Unknown, known))
}
