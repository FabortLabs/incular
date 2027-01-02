//! Renderer- and platform-neutral retained accessibility semantics.
//!
//! This crate owns the semantic data model and its generational retained tree.
//! Widget trees map their persistent identities to these nodes, while runtimes
//! and native adapters communicate exclusively through `SemanticNodeId` and
//! `SemanticAction`.

use incular_core::{Arena, ArenaId, Rect};
use std::{
    cmp::Ordering,
    collections::VecDeque,
    fmt::Write,
    hash::{Hash, Hasher},
    sync::Arc,
};

mod attributed_string;
mod child_configurations;
mod contrast;
mod custom_action;
mod detached;
mod evaluation;
mod label_builder;
mod role_checks;
mod sort_key;
mod text_runs;
mod visibility;
pub use attributed_string::{
    AttributedString, InvalidStringAttribute, SemanticTextAttributes, StringAttribute,
};
pub use child_configurations::{
    ChildSemanticsConfigurationsResult, ChildSemanticsConfigurationsResultBuilder,
    DuplicateChildSemanticsConfiguration,
};
pub use contrast::{
    ContrastImage, ContrastSample, ContrastViolation, InvalidContrastImage, TextContrastCandidate,
    TextContrastSettings, TextContrastViolation,
};
pub use custom_action::{CustomSemanticsAction, CustomSemanticsActionId};
pub use detached::{
    DetachedSemanticId, DetachedSemanticNode, DetachedSemantics, SemanticsActionCallback,
    SemanticsConfiguration,
};
pub use evaluation::{AccessibilityEvaluation, AccessibilityIssue, AccessibilityViolation};
pub use incular_core::TextDirection;
pub use label_builder::SemanticsLabelBuilder;
pub use role_checks::{SemanticRoleIssue, SemanticRoleIssueKind};
pub use sort_key::{
    CustomSemanticsSortKey, IncompatibleSemanticsSortKeyTypes, SemanticsSortKeyRef,
};
pub use text_runs::{
    MAX_TEXT_RUN_CHARACTERS, SemanticCharacter, SemanticText, SemanticTextLine, SemanticTextLines,
    SemanticTextRun, SemanticTextSource,
};
pub use visibility::{InvisibleSemanticsNode, InvisibleSemanticsNodes};

/// Framework-only metadata used to identify a node without changing what
/// assistive technology says. The name is diagnostic; cloning a tag
/// preserves its identity, but two separately created tags are distinct.
#[derive(Clone, Debug)]
pub struct SemanticsTag(Arc<str>);

impl SemanticsTag {
    #[must_use]
    pub fn new(name: impl AsRef<str>) -> Self {
        Self(Arc::from(name.as_ref()))
    }

    #[must_use]
    pub fn name(&self) -> &str {
        &self.0
    }
}

impl PartialEq for SemanticsTag {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for SemanticsTag {}

impl Hash for SemanticsTag {
    fn hash<H: Hasher>(&self, state: &mut H) {
        std::ptr::hash(Arc::as_ptr(&self.0), state);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SemanticNodeId(pub ArenaId);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    Button,
    Text,
    TextField,
    TextArea,
    List,
    ListItem,
    /// A list whose items open to show more items under them.
    Tree,
    /// One item of a tree. Its state carries the level, whether it is
    /// expanded, and its place among its siblings.
    TreeItem,
    /// A tabular collection of semantic rows.
    Table,
    /// One row of a table.
    Row,
    /// One data cell inside a row.
    Cell,
    /// A header cell that labels a column.
    ColumnHeader,
    ScrollView,
    GenericContainer,
    Checkbox,
    Radio,
    RadioGroup,
    /// A two-state toggle distinct from a momentary button.
    Switch,
    Slider,
    Menu,
    MenuBar,
    Dialog,
    /// A modal alert that needs the user's attention.
    AlertDialog,
    /// Time-sensitive information that should be announced promptly.
    Alert,
    /// Advisory information that does not interrupt the current task.
    Status,
    /// A region containing form controls.
    Form,
    Complementary,
    ContentInfo,
    Main,
    Navigation,
    Region,
    Image,
    Heading,
    Link,
    Group,
    Tab,
    TabList,
    TabPanel,
    MenuItem,
    MenuItemCheckbox,
    MenuItemRadio,
    ProgressBar,
    Meter,
    SearchField,
}

pub type SemanticRole = Role;

/// What this annotation blocks from accessibility focus, independently
/// of the widget's real input focus.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AccessibilityFocusBlockType {
    #[default]
    None,
    BlockNode,
    BlockSubtree,
}

impl AccessibilityFocusBlockType {
    #[must_use]
    pub const fn blocks_focus(self) -> bool {
        !matches!(self, Self::None)
    }

    /// A merged node receives the strongest block of its contributors.
    #[must_use]
    pub const fn merge(self, other: Self) -> Self {
        match (self, other) {
            (Self::BlockSubtree, _) | (_, Self::BlockSubtree) => Self::BlockSubtree,
            (Self::BlockNode, _) | (_, Self::BlockNode) => Self::BlockNode,
            _ => Self::None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SemanticActionKind {
    Focus,
    Activate,
    SetText,
    SetSelection,
    Increment,
    Decrement,
    ScrollForward,
    ScrollBackward,
    ScrollLeft,
    ScrollRight,
    ScrollUp,
    ScrollDown,
    /// Flutter `SemanticsAction.scrollToOffset`.
    ScrollToOffset,
    /// Flutter's `SemanticsAction.longPress`: a press-and-hold activation.
    LongPress,
    /// Flutter's `SemanticsAction.showOnScreen`: reveal the node inside its
    /// nearest scroll viewport.
    ShowOnScreen,
    /// An application-defined action with a canonical identifier.
    Custom,
    /// Flutter's `SemanticsAction.dismiss`: dismiss the current surface.
    Dismiss,
    Copy,
    Cut,
    Paste,
    Expand,
    Collapse,
    MoveCursorForwardByCharacter,
    MoveCursorBackwardByCharacter,
    MoveCursorForwardByWord,
    MoveCursorBackwardByWord,
    DidGainAccessibilityFocus,
    DidLoseAccessibilityFocus,
}

impl SemanticActionKind {
    /// Accessibility focus notifications are separate from requests to
    /// change input focus and survive a block of user actions.
    #[must_use]
    pub const fn is_accessibility_focus_notification(self) -> bool {
        matches!(
            self,
            Self::DidGainAccessibilityFocus | Self::DidLoseAccessibilityFocus
        )
    }

    /// Whether this action requests a physical rather than logical scroll.
    #[must_use]
    pub const fn is_directional_scroll(self) -> bool {
        matches!(
            self,
            Self::ScrollLeft | Self::ScrollRight | Self::ScrollUp | Self::ScrollDown
        )
    }
}

/// Action declarations masked by user-action blocking. This diagnostic
/// set is never advertised to platform adapters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BlockedSemanticActions(u32);

impl BlockedSemanticActions {
    const REPORT_ORDER: [SemanticActionKind; 26] = {
        use SemanticActionKind::*;
        [
            Activate,
            LongPress,
            ScrollLeft,
            ScrollRight,
            ScrollUp,
            ScrollDown,
            Increment,
            Decrement,
            ShowOnScreen,
            MoveCursorForwardByCharacter,
            MoveCursorBackwardByCharacter,
            SetSelection,
            Copy,
            Cut,
            Paste,
            Dismiss,
            MoveCursorForwardByWord,
            MoveCursorBackwardByWord,
            SetText,
            Focus,
            ScrollToOffset,
            Expand,
            Collapse,
            Custom,
            ScrollForward,
            ScrollBackward,
        ]
    };

    const fn bit(action: SemanticActionKind) -> u32 {
        const { assert!((SemanticActionKind::DidLoseAccessibilityFocus as u32) < u32::BITS) };
        1 << action as u32
    }

    /// Records a masked user action, leaving accessibility lifecycle
    /// notifications outside the block.
    pub fn add(&mut self, action: SemanticActionKind) {
        if !action.is_accessibility_focus_notification() {
            self.0 |= Self::bit(action);
        }
    }

    #[must_use]
    pub fn contains(self, action: SemanticActionKind) -> bool {
        self.0 & Self::bit(action) != 0
    }

    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn iter(self) -> impl Iterator<Item = SemanticActionKind> {
        Self::REPORT_ORDER
            .into_iter()
            .filter(move |&action| self.contains(action))
    }
}

/// A request received from a native accessibility adapter. Text offsets use
/// the editing model's UTF-8 byte indexing convention.
#[derive(Clone, Debug, PartialEq)]
pub enum SemanticAction {
    Focus,
    Activate,
    SetText(String),
    SetSelection {
        base: usize,
        extent: usize,
    },
    Increment,
    Decrement,
    ScrollForward,
    ScrollBackward,
    ScrollLeft,
    ScrollRight,
    ScrollUp,
    ScrollDown,
    /// Jump to an absolute logical offset; a one-dimensional view takes
    /// the coordinate on its own axis.
    ScrollToOffset {
        x: f64,
        y: f64,
    },
    LongPress,
    ShowOnScreen,
    Custom(CustomSemanticsActionId),
    Dismiss,
    Copy,
    Cut,
    Paste,
    Expand,
    Collapse,
    MoveCursorForwardByCharacter {
        extend_selection: bool,
    },
    MoveCursorBackwardByCharacter {
        extend_selection: bool,
    },
    MoveCursorForwardByWord {
        extend_selection: bool,
    },
    MoveCursorBackwardByWord {
        extend_selection: bool,
    },
    DidGainAccessibilityFocus,
    DidLoseAccessibilityFocus,
}

impl SemanticAction {
    #[must_use]
    pub const fn kind(&self) -> SemanticActionKind {
        match self {
            Self::DidGainAccessibilityFocus => SemanticActionKind::DidGainAccessibilityFocus,
            Self::DidLoseAccessibilityFocus => SemanticActionKind::DidLoseAccessibilityFocus,
            Self::Focus => SemanticActionKind::Focus,
            Self::Activate => SemanticActionKind::Activate,
            Self::SetText(_) => SemanticActionKind::SetText,
            Self::SetSelection { .. } => SemanticActionKind::SetSelection,
            Self::Increment => SemanticActionKind::Increment,
            Self::Decrement => SemanticActionKind::Decrement,
            Self::ScrollForward => SemanticActionKind::ScrollForward,
            Self::ScrollBackward => SemanticActionKind::ScrollBackward,
            Self::ScrollLeft => SemanticActionKind::ScrollLeft,
            Self::ScrollRight => SemanticActionKind::ScrollRight,
            Self::ScrollUp => SemanticActionKind::ScrollUp,
            Self::ScrollDown => SemanticActionKind::ScrollDown,
            Self::ScrollToOffset { .. } => SemanticActionKind::ScrollToOffset,
            Self::LongPress => SemanticActionKind::LongPress,
            Self::ShowOnScreen => SemanticActionKind::ShowOnScreen,
            Self::Custom(_) => SemanticActionKind::Custom,
            Self::Dismiss => SemanticActionKind::Dismiss,
            Self::Copy => SemanticActionKind::Copy,
            Self::Cut => SemanticActionKind::Cut,
            Self::Paste => SemanticActionKind::Paste,
            Self::Expand => SemanticActionKind::Expand,
            Self::Collapse => SemanticActionKind::Collapse,
            Self::MoveCursorForwardByWord { .. } => SemanticActionKind::MoveCursorForwardByWord,
            Self::MoveCursorBackwardByWord { .. } => SemanticActionKind::MoveCursorBackwardByWord,
            Self::MoveCursorForwardByCharacter { .. } => {
                SemanticActionKind::MoveCursorForwardByCharacter
            }
            Self::MoveCursorBackwardByCharacter { .. } => {
                SemanticActionKind::MoveCursorBackwardByCharacter
            }
        }
    }
}

/// Flutter's `OrdinalSortKey`: orders a node among its siblings. Keys with the
/// same `name` form one group; keys without a name sort before named ones.
#[derive(Clone, Debug, PartialEq)]
pub struct OrdinalSortKey {
    pub order: f64,
    pub name: Option<String>,
}

impl OrdinalSortKey {
    /// A key with no group name. A non-finite `order` becomes `0.0`.
    #[must_use]
    pub fn new(order: f64) -> Self {
        Self {
            order: if order.is_finite() { order } else { 0.0 },
            name: None,
        }
    }

    /// A key in the named group `name`.
    #[must_use]
    pub fn named(order: f64, name: impl Into<String>) -> Self {
        Self {
            name: Some(name.into()),
            ..Self::new(order)
        }
    }

    /// Flutter's ordinal comparison: unnamed keys precede named ones,
    /// different names compare by UTF-16 code units, and identical names
    /// defer to the numeric value. Signed zero remains a numeric tie.
    #[must_use]
    pub fn compare_to(&self, other: &Self) -> Ordering {
        sort_key::compare_names(self.name.as_deref(), other.name.as_deref()).then_with(|| {
            if self.order == other.order {
                Ordering::Equal
            } else {
                self.order.total_cmp(&other.order)
            }
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TextSelection {
    pub base: usize,
    pub extent: usize,
}

/// Value of a checkable control. `None` in [`SemanticState::checked`] means the
/// node is not checkable; an indeterminate control is still checkable.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CheckedState {
    #[default]
    Unchecked,
    Checked,
    Indeterminate,
}

impl CheckedState {
    #[must_use]
    pub const fn is_checked(self) -> bool {
        matches!(self, Self::Checked)
    }
}

impl From<bool> for CheckedState {
    fn from(checked: bool) -> Self {
        if checked {
            Self::Checked
        } else {
            Self::Unchecked
        }
    }
}

impl std::fmt::Display for CheckedState {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Unchecked => "false",
            Self::Checked => "true",
            Self::Indeterminate => "mixed",
        })
    }
}

/// Main axis used by a one-dimensional semantic scroll view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SemanticScrollAxis {
    Horizontal,
    Vertical,
}

/// Logical scroll values exported without rounding or string parsing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SemanticScrollMetrics {
    pub axis: SemanticScrollAxis,
    pub reverse: bool,
    pub offset: f64,
    pub minimum: f64,
    pub maximum: f64,
    /// Total indexed children in this scroller, when known. This is not
    /// the number of nodes retained in the current semantic cache.
    pub child_count: Option<usize>,
    /// The first visible indexed child, excluding pinned content.
    pub first_visible_index: Option<usize>,
}

/// Platform semantic hit testing, independent of ordinary widget pointers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SemanticsHitTestBehavior {
    /// Let the platform infer a policy.
    #[default]
    Defer,
    /// Receive pointer events and block other nodes behind this one.
    Opaque,
    /// Pass pointer events through this node.
    Transparent,
}

/// Explicit validation state, distinct from editable/enabled state and
/// from a control that has not been validated.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SemanticValidationResult {
    #[default]
    None,
    Valid,
    Invalid,
}

impl SemanticValidationResult {
    /// A subtree is invalid if any compatible annotation is invalid;
    /// validity otherwise outranks an unspecified result.
    #[must_use]
    pub const fn merge(self, other: Self) -> Self {
        match (self, other) {
            (Self::Invalid, _) | (_, Self::Invalid) => Self::Invalid,
            (Self::Valid, _) | (_, Self::Valid) => Self::Valid,
            _ => Self::None,
        }
    }
}

/// Heading and validity metadata shared by the declarative annotation,
/// the laid-out render sliver, and the retained semantic graph.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SemanticAnnotationMetadata {
    pub heading_level: Option<u8>,
    pub validation_result: SemanticValidationResult,
}

impl SemanticAnnotationMetadata {
    /// A parent's heading overrides a child's. Invalid validation overrides
    /// valid, and valid overrides an unspecified result.
    pub fn absorb(&mut self, child: Self) {
        self.heading_level = self.heading_level.or(child.heading_level);
        self.validation_result = self.validation_result.merge(child.validation_result);
    }
}

/// Independent annotations that cannot be represented by a single native
/// accessibility role. Flutter allows several of these on the same node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SemanticAnnotationFlag {
    Button,
    Slider,
    KeyboardKey,
    Link,
    TextField,
    Header,
    Image,
    MutuallyExclusiveGroup,
    ScopesRoute,
    NamesRoute,
}

impl SemanticAnnotationFlag {
    const fn bit(self) -> u16 {
        1 << self as u16
    }
}

/// Compact annotation flags, including explicit false where supplied.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SemanticAnnotationFlags {
    specified: u16,
    enabled: u16,
}

impl SemanticAnnotationFlags {
    #[must_use]
    pub const fn get(self, flag: SemanticAnnotationFlag) -> Option<bool> {
        let bit = flag.bit();
        if self.specified & bit == 0 {
            None
        } else {
            Some(self.enabled & bit != 0)
        }
    }

    pub fn set(&mut self, flag: SemanticAnnotationFlag, value: bool) {
        let bit = flag.bit();
        self.specified |= bit;
        if value {
            self.enabled |= bit;
        } else {
            self.enabled &= !bit;
        }
    }

    /// Applies explicit values without overwriting unspecified flags.
    pub fn overlay(&mut self, other: Self) {
        self.specified |= other.specified;
        self.enabled = (self.enabled & !other.specified) | other.enabled;
    }

    /// Unions independent flags when descendant annotations are absorbed.
    #[must_use]
    pub const fn merge(self, other: Self) -> Self {
        Self {
            specified: self.specified | other.specified,
            enabled: self.enabled | other.enabled,
        }
    }
}

/// Describes the kind of input announced by assistive technology. It does
/// not configure the software keyboard or edit the value.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SemanticsInputType {
    #[default]
    None,
    Text,
    Url,
    Phone,
    Search,
    Email,
}

/// Optional textual limits as declared by an accessible slider or meter.
/// Numeric limits remain available to native accessibility adapters.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SemanticValueBoundsText {
    pub min: Option<String>,
    pub max: Option<String>,
}

/// The size of a table, on the table, or a place in it, on a cell. A table
/// that builds only the cells on screen has no other way to say how large it
/// is. Counts and indexes start with the header, which is row 0.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SemanticTableInfo {
    pub rows: Option<usize>,
    pub columns: Option<usize>,
    pub row: Option<usize>,
    pub column: Option<usize>,
    /// How the rows are ordered by the column of a header.
    pub sort: Option<SemanticSortDirection>,
}

impl SemanticTableInfo {
    /// What a table says of itself.
    #[must_use]
    pub const fn size(rows: usize, columns: usize) -> Self {
        Self {
            rows: Some(rows),
            columns: Some(columns),
            row: None,
            column: None,
            sort: None,
        }
    }

    /// What a cell or a header says of itself.
    #[must_use]
    pub const fn cell(row: usize, column: usize) -> Self {
        Self {
            rows: None,
            columns: None,
            row: Some(row),
            column: Some(column),
            sort: None,
        }
    }
}

/// The order of the rows of a sorted table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SemanticSortDirection {
    Ascending,
    Descending,
}

/// Named traversal changes assistive reading order without moving paint
/// or hit-test ancestry. The browser projects these links as DOM ownership.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SemanticTraversalLinks {
    pub parent_identifier: Option<Arc<str>>,
    pub child_identifier: Option<Arc<str>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SemanticState {
    /// Whether the node accepts input. Flutter's default is "unspecified",
    /// which assistive technology reads as enabled, so the default here is
    /// `true` and only an explicit `false` disables an interactive node.
    pub enabled: bool,
    /// Whether the node explicitly reports an enabled flag. Consumers that
    /// need the Flutter tri-state should use [Self::enabled_state].
    pub has_enabled_state: bool,
    pub focused: bool,
    pub focusable: bool,
    /// Explicit semantic focus state; absent when derived from a real
    /// keyboard focus target. False still declares the node focusable.
    pub declared_focused: Option<bool>,
    /// Legacy explicit override of the focusable semantics flag.
    pub declared_focusable: Option<bool>,
    /// Effective Flutter accessibility focus scope for this semantic node.
    pub accessibility_focus_block_type: AccessibilityFocusBlockType,
    /// Declared user actions omitted from the native action list because
    /// this node is covered by a user-action block.
    pub blocked_user_actions: BlockedSemanticActions,
    /// Preferred hit policy for platforms supporting semantic overlays.
    pub hit_test_behavior: SemanticsHitTestBehavior,
    /// The host's embedded view identifier, if an acknowledged native
    /// subtree is represented by this framework semantic boundary.
    pub platform_view_id: Option<u64>,
    pub selected: bool,
    /// Whether selection was explicitly reported, even when false.
    pub has_selected_state: bool,
    pub checked: Option<CheckedState>,
    pub expanded: Option<bool>,
    /// Independent Flutter annotation flags; a bridge can still choose
    /// one primary platform role from the semantic node.
    pub annotation_flags: SemanticAnnotationFlags,
    pub read_only: bool,
    pub editable: bool,
    pub input_type: SemanticsInputType,
    /// Whether a text field's value is visually obscured (for example a
    /// password field).  Keeping this in the portable tree lets native
    /// accessibility adapters make the same privacy decision as the widget
    /// layer without exposing the clear-text paint representation.
    pub obscured: bool,
    pub multiline: bool,
    pub selection: Option<TextSelection>,
    /// Zero-based index supplied by a logical collection, including when the
    /// node has not been attached to a tree yet.
    pub item_index: Option<usize>,
    pub set_size: Option<usize>,
    /// The size of a table or a place in it.
    pub table: Option<Box<SemanticTableInfo>>,
    /// Indicates that the node's value is still being produced.
    pub busy: bool,
    /// Legacy invalid flag, which still takes precedence over a valid result.
    pub invalid: bool,
    /// Flutter's `validationResult`, including explicit validity.
    pub validation_result: SemanticValidationResult,
    /// Whether the user must provide a value.
    pub required: bool,
    /// Whether the author explicitly declared a required or optional value.
    pub has_required_state: bool,
    /// Numeric range/value metadata used by sliders, meters, and progress
    /// indicators. Values stay floating point because Flutter controls do.
    pub numeric_value: Option<f64>,
    pub numeric_min: Option<f64>,
    pub numeric_max: Option<f64>,
    pub numeric_step: Option<f64>,
    pub value_bounds_text: Option<Arc<SemanticValueBoundsText>>,
    /// Heading level in the portable tree (1 is the most prominent level).
    pub heading_level: Option<u8>,
    /// How deep a [`Role::TreeItem`] is nested. Items at the root are level 1.
    pub level: Option<u16>,
    /// Flutter's `hasToggledState`/`isToggled`, for on/off controls such as
    /// switches; `None` when the node has no toggled state.
    pub toggled: Option<bool>,
    /// Flutter's `isHidden`: present in the tree but not currently visible,
    /// such as an off-screen item a screen reader may scroll to.
    pub hidden: bool,
    /// Flutter `hasImplicitScrolling`.
    pub has_implicit_scrolling: bool,
    /// A viewport can reveal this node through the renderer's default
    /// ShowOnScreen fallback. This is not an explicitly advertised action.
    pub implicit_show_on_screen: bool,
    /// The renderer can focus this text field when a platform asks for it.
    /// As in Flutter, the field does not advertise the action itself.
    pub implicit_focus: bool,
    pub scroll_metrics: Option<SemanticScrollMetrics>,
    /// Flutter's `isLiveRegion`: changes are announced politely.
    pub live_region: bool,
    /// Base direction of the node’s accessible label.
    pub text_direction: Option<TextDirection>,
    /// BCP-47 pronunciation locale inherited from the nearest semantic scope.
    pub locale: Option<std::sync::Arc<str>>,
    /// Optional pronunciation spans for the node’s semantic strings.
    pub text_attributes: Option<std::sync::Arc<SemanticTextAttributes>>,
    /// Flutter's `tooltip`.
    pub tooltip: Option<String>,
    /// Flutter's `linkUrl`: where a link node navigates.
    pub link_url: Option<String>,
    /// Flutter's `identifier`: a stable platform identifier (Android
    /// resource-id, iOS accessibilityIdentifier) for UI automation.
    pub identifier: Option<String>,
    /// Identifiers of nodes whose visibility this node controls, in stable
    /// discovery order. Targets need not be present in the current tree.
    pub controls_nodes: Option<std::sync::Arc<[String]>>,
    /// The optional named traversal relationship declared on this node.
    pub traversal_links: Option<Arc<SemanticTraversalLinks>>,
    /// Flutter's `increasedValue`: the value an increment action would
    /// produce, for steppers and sliders.
    pub increased_value: Option<String>,
    /// Flutter's `decreasedValue`: the value a decrement action would
    /// produce.
    pub decreased_value: Option<String>,
    /// Optional length metadata in Unicode scalar values, not UTF-8 bytes.
    pub max_value_length: Option<usize>,
    pub current_value_length: Option<usize>,
    /// Flutter's `sortKey`: the traversal position of this node among its
    /// siblings. Siblings with compatible keys are reordered (see
    /// `OrdinalSortKey`); unkeyed siblings keep their widget order.
    pub sort_key: Option<OrdinalSortKey>,
    /// A typed custom sort key takes precedence over an ordinal key.
    pub custom_sort_key: Option<CustomSemanticsSortKey>,
    /// Flutter's `container`: the node is always its own accessibility node,
    /// even without other metadata.
    pub container: bool,
    /// Flutter's `explicitChildNodes`: when this node merges its descendants,
    /// its children stay separate nodes instead.
    pub explicit_child_nodes: bool,
    /// Framework tags; host accessibility bridges do not export them.
    pub tags: Box<[SemanticsTag]>,
    /// Canonical action identifiers provided by the node or absorbed children.
    pub custom_actions: Box<[CustomSemanticsActionId]>,
}

impl SemanticState {
    /// Unions a controls relation without reordering existing identifiers.
    pub fn absorb_controls_nodes(
        target: &mut Option<std::sync::Arc<[String]>>,
        nodes: &std::sync::Arc<[String]>,
    ) {
        let Some(current) = target else {
            *target = Some(nodes.clone());
            return;
        };
        let mut additions = nodes
            .iter()
            .filter(|node| !current.contains(node))
            .peekable();
        if additions.peek().is_some() {
            let mut combined = current.to_vec();
            for node in additions {
                if !combined.contains(node) {
                    combined.push(node.clone());
                }
            }
            *target = Some(combined.into());
        }
    }

    /// Published input focus as a tri-state: `None` for a node that is not
    /// focusable, `Some(false)` for a focusable node without focus, and
    /// `Some(true)` for a focused node. Accessibility blocking can suppress
    /// this semantic state without moving independent keyboard focus.
    #[must_use]
    pub const fn input_focus_state(&self) -> Option<bool> {
        if self.focusable && !self.accessibility_focus_block_type.blocks_focus() {
            Some(self.focused)
        } else {
            None
        }
    }

    /// Selection where it was explicitly reported. A legacy producer that
    /// sets `selected` to true also declares a selected item.
    #[must_use]
    pub const fn declared_selected(&self) -> Option<bool> {
        if self.has_selected_state || self.selected {
            Some(self.selected)
        } else {
            None
        }
    }

    /// Effective override of the input-focus flag. A focused declaration
    /// takes precedence over the legacy focusable declaration.
    #[must_use]
    pub const fn declared_input_focusable(&self) -> Option<bool> {
        if self.declared_focused.is_some() {
            Some(true)
        } else {
            self.declared_focusable
        }
    }

    #[must_use]
    pub const fn effective_validation_result(&self) -> SemanticValidationResult {
        if self.invalid {
            SemanticValidationResult::Invalid
        } else {
            self.validation_result
        }
    }

    #[must_use]
    pub const fn is_invalid(&self) -> bool {
        matches!(
            self.effective_validation_result(),
            SemanticValidationResult::Invalid
        )
    }

    /// Adds a tag once, preserving discovery order.
    pub fn add_tag(&mut self, tag: SemanticsTag) {
        if !self.tags.contains(&tag) {
            let mut tags = std::mem::take(&mut self.tags).into_vec();
            tags.push(tag);
            self.tags = tags.into_boxed_slice();
        }
    }

    /// Flutter's isEnabled flag: omitted, explicitly enabled or disabled.
    #[must_use]
    pub const fn enabled_state(&self) -> Option<bool> {
        // Writing the older public effective value to false is always
        // an explicit disable, even without setting the presence flag.
        if self.has_enabled_state || !self.enabled {
            Some(self.enabled)
        } else {
            None
        }
    }

    /// Retains the distinction between unspecified and explicitly optional.
    #[must_use]
    pub const fn required_state(&self) -> Option<bool> {
        // Legacy direct writes of true still declare a required value.
        if self.has_required_state || self.required {
            Some(self.required)
        } else {
            None
        }
    }

    pub const fn set_required_state(&mut self, value: Option<bool>) {
        self.has_required_state = value.is_some();
        self.required = matches!(value, Some(true));
    }

    /// Updates both the declared flag and the effective input state.
    pub const fn set_enabled_state(&mut self, value: Option<bool>) {
        self.has_enabled_state = value.is_some();
        self.enabled = match value {
            Some(enabled) => enabled,
            None => true,
        };
    }
}

impl Default for SemanticState {
    fn default() -> Self {
        Self {
            enabled: true,
            has_enabled_state: false,
            focused: false,
            focusable: false,
            declared_focused: None,
            declared_focusable: None,
            accessibility_focus_block_type: AccessibilityFocusBlockType::None,
            blocked_user_actions: BlockedSemanticActions::default(),
            hit_test_behavior: SemanticsHitTestBehavior::Defer,
            platform_view_id: None,
            selected: false,
            has_selected_state: false,
            checked: None,
            expanded: None,
            annotation_flags: SemanticAnnotationFlags::default(),
            read_only: false,
            editable: false,
            input_type: SemanticsInputType::None,
            obscured: false,
            multiline: false,
            selection: None,
            item_index: None,
            set_size: None,
            table: None,
            busy: false,
            invalid: false,
            validation_result: SemanticValidationResult::None,
            required: false,
            has_required_state: false,
            numeric_value: None,
            numeric_min: None,
            numeric_max: None,
            numeric_step: None,
            value_bounds_text: None,
            heading_level: None,
            level: None,
            toggled: None,
            hidden: false,
            has_implicit_scrolling: false,
            implicit_show_on_screen: false,
            implicit_focus: false,
            scroll_metrics: None,
            live_region: false,
            text_direction: None,
            locale: None,
            text_attributes: None,
            tooltip: None,
            link_url: None,
            identifier: None,
            controls_nodes: None,
            traversal_links: None,
            increased_value: None,
            decreased_value: None,
            max_value_length: None,
            current_value_length: None,
            sort_key: None,
            custom_sort_key: None,
            container: false,
            explicit_child_nodes: false,
            tags: Box::default(),
            custom_actions: Box::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SemanticNode {
    pub id: SemanticNodeId,
    pub role: Role,
    pub label: Option<String>,
    pub value: Option<String>,
    pub description: Option<String>,
    pub bounds: Rect,
    pub state: SemanticState,
    pub actions: Vec<SemanticActionKind>,
    pub children: Vec<SemanticNodeId>,
}

impl SemanticNode {
    /// Whether an explicit action or a renderer fallback can be dispatched.
    #[must_use]
    pub fn supports_action(&self, action: SemanticActionKind) -> bool {
        self.actions.contains(&action)
            || match action {
                SemanticActionKind::ShowOnScreen => self.state.implicit_show_on_screen,
                SemanticActionKind::Focus => self.state.implicit_focus,
                _ => false,
            }
    }

    /// Returns the node's framework-only tags.
    #[must_use]
    pub fn tags(&self) -> &[SemanticsTag] {
        &self.state.tags
    }

    #[must_use]
    pub fn is_tagged(&self, tag: &SemanticsTag) -> bool {
        self.tags().contains(tag)
    }
}

impl std::fmt::Display for SemanticNode {
    fn fmt(&self, output: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(output, "{:?}#{:?}", self.role, self.id)?;
        if let Some(index) = self.state.item_index {
            write!(output, " indexInParent: {index}")?;
        }
        Ok(())
    }
}

/// Which retained child order to show in a semantics diagnostic.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DebugSemanticsDumpOrder {
    /// The order used by assistive technology for traversal.
    #[default]
    Traversal,
    /// The inverse of hit-test order: back to front, as painted.
    InverseHitTest,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SemanticsDiagnostics {
    pub nodes_created: u64,
    pub nodes_removed: u64,
    pub nodes_updated: u64,
    pub property_updates: u64,
    pub geometry_updates: u64,
    pub native_updates: u64,
    pub actions_received: u64,
    /// Monotonically increases only when the retained semantic graph changes.
    /// Native adapters use this to avoid rebuilding or even walking an
    /// unchanged tree on paint/compositor-only frames.
    pub revisions: u64,
}

/// Whether two different states are equal but for their tags, which are left
/// in place.
fn differ_only_in_tags(old: &mut SemanticState, new: &mut SemanticState) -> bool {
    let tags = (std::mem::take(&mut old.tags), std::mem::take(&mut new.tags));
    let same = old == new;
    (old.tags, new.tags) = tags;
    same
}

/// A retained node and the graph revision that last inserted or changed it.
struct RetainedNode {
    node: Option<SemanticNode>,
    changed_at: u64,
    /// The last such revision that changed more than framework tags.
    exported_at: u64,
    /// The last such revision that changed more than the bounds.
    content_at: u64,
}

/// Retained semantic arena. IDs are generational, so stale platform actions
/// cannot address a node that later reuses the same storage slot.
pub struct SemanticsTree {
    nodes: Arena<RetainedNode>,
    parked: usize,
    // Latest content revision per contiguous block of 64 arena slots.
    block_revisions: Vec<u64>,
    // ID-only history, allocated on the first removal. Each projection
    // reads at its own pace without keeping detached node data alive.
    detachments: VecDeque<SemanticNodeId>,
    focused: std::collections::BTreeSet<ArenaId>,
    /// Parentless nodes in logical order. Layout-only ancestors create no
    /// semantic node, so a retained graph can be a forest; the first entry
    /// is the designated root.
    roots: Vec<SemanticNodeId>,
    diagnostics: SemanticsDiagnostics,
    #[cfg(debug_assertions)]
    _allocation: incular_core::memory::allocations::ObjectLifetime,
}

impl Default for SemanticsTree {
    fn default() -> Self {
        Self {
            nodes: Arena::new(),
            parked: 0,
            block_revisions: Vec::new(),
            detachments: VecDeque::new(),
            focused: Default::default(),
            roots: Vec::new(),
            diagnostics: SemanticsDiagnostics::default(),
            #[cfg(debug_assertions)]
            _allocation: incular_core::memory::allocations::ObjectLifetime::new(
                "semantics",
                "SemanticsOwner",
            ),
        }
    }
}

impl SemanticsTree {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
    /// The designated root: the first of [`Self::roots`].
    #[must_use]
    // A `Vec` does not dereference to its slice in a `const fn`.
    #[allow(clippy::unnecessary_as_slice)]
    pub const fn root(&self) -> Option<SemanticNodeId> {
        self.roots.as_slice().first().copied()
    }
    /// Every parentless node in logical order. Platform projections must
    /// attach all of them; the graph is a forest whenever a layout-only
    /// widget has several semantic children.
    #[must_use]
    pub fn roots(&self) -> &[SemanticNodeId] {
        &self.roots
    }
    /// Replaces the roots with a single designated root, or none.
    pub fn set_root(&mut self, root: Option<SemanticNodeId>) {
        self.set_roots(root);
    }
    /// Replaces the roots, in logical order. Changing them advances the
    /// revision so projections republish their host node.
    pub fn set_roots(&mut self, roots: impl IntoIterator<Item = SemanticNodeId>) {
        let mut changed = false;
        let mut len = 0;
        for root in roots {
            match self.roots.get_mut(len) {
                Some(slot) if *slot == root => {}
                Some(slot) => {
                    *slot = root;
                    changed = true;
                }
                None => {
                    self.roots.push(root);
                    changed = true;
                }
            }
            len += 1;
        }
        if len != self.roots.len() {
            self.roots.truncate(len);
            changed = true;
        }
        if changed {
            self.diagnostics.revisions = self.diagnostics.revisions.wrapping_add(1);
        }
    }
    #[must_use]
    pub fn node(&self, id: SemanticNodeId) -> Option<&SemanticNode> {
        self.nodes.get(id.0)?.node.as_ref()
    }
    #[must_use]
    pub fn len(&self) -> usize {
        self.nodes.len() - self.parked
    }
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    #[must_use]
    pub const fn diagnostics(&self) -> SemanticsDiagnostics {
        self.diagnostics
    }

    /// Revision of the retained semantic graph.
    ///
    /// This is deliberately independent from paint and compositor state.  A
    /// platform bridge can use it as a cheap dirty signal before performing
    /// any projection work.
    #[must_use]
    pub const fn revision(&self) -> u64 {
        self.diagnostics.revisions
    }

    pub fn insert(&mut self, node: SemanticNode) -> SemanticNodeId {
        self.diagnostics.revisions = self.diagnostics.revisions.wrapping_add(1);
        let id = SemanticNodeId(self.nodes.insert(RetainedNode {
            node: Some(node),
            changed_at: self.diagnostics.revisions,
            exported_at: self.diagnostics.revisions,
            content_at: self.diagnostics.revisions,
        }));
        self.nodes
            .get_mut(id.0)
            .and_then(|slot| slot.node.as_mut())
            .expect("new semantic node")
            .id = id;
        if self.node(id).expect("new semantic node").state.focused {
            self.focused.insert(id.0);
        }
        let block = id.0.index() as usize / 64;
        if block == self.block_revisions.len() {
            self.block_revisions.push(0);
        }
        self.block_revisions[block] = self.diagnostics.revisions;
        self.diagnostics.nodes_created += 1;
        id
    }

    pub fn update(&mut self, id: SemanticNodeId, mut node: SemanticNode) -> bool {
        let Some(retained) = self.nodes.get_mut(id.0) else {
            return false;
        };
        let Some(old) = &mut retained.node else {
            return false;
        };
        let geometry_changed = old.bounds != node.bounds;
        let content_changed = old.role != node.role
            || old.label != node.label
            || old.value != node.value
            || old.description != node.description
            || old.actions != node.actions
            || old.children != node.children;
        let state_changed = old.state != node.state;
        let properties_changed = content_changed || state_changed;
        if properties_changed || geometry_changed {
            let exported = geometry_changed
                || content_changed
                || !differ_only_in_tags(&mut old.state, &mut node.state);
            if old.state.focused != node.state.focused {
                if node.state.focused {
                    self.focused.insert(id.0);
                } else {
                    self.focused.remove(&id.0);
                }
            }
            // The arena slot owns identity. Treat the supplied record as
            // replacement data, just as insert ignores its placeholder ID.
            *old = SemanticNode { id, ..node };
            self.diagnostics.nodes_updated += 1;
            self.diagnostics.revisions = self.diagnostics.revisions.wrapping_add(1);
            retained.changed_at = self.diagnostics.revisions;
            if properties_changed {
                retained.content_at = retained.changed_at;
            }
            if exported {
                retained.exported_at = retained.changed_at;
            }
            self.block_revisions[id.0.index() as usize / 64] = retained.changed_at;
        }
        if properties_changed {
            self.diagnostics.property_updates += 1;
        }
        if geometry_changed {
            self.diagnostics.geometry_updates += 1;
        }
        true
    }

    /// Updates only `bounds` and `children` of a retained node, leaving its
    /// role, text, state and actions untouched and uncopied. Reports the same
    /// revision and diagnostics changes as [`Self::update`] would for a node
    /// whose other properties are unchanged. Returns `false` for a stale id.
    pub fn update_geometry(
        &mut self,
        id: SemanticNodeId,
        bounds: Rect,
        children: &[SemanticNodeId],
    ) -> bool {
        self.update_geometry_and_visibility(id, bounds, children, None)
    }

    /// Updates geometry and the visibility flag when it derives from a
    /// retained clipping boundary. Other semantic properties stay untouched.
    pub fn update_geometry_and_visibility(
        &mut self,
        id: SemanticNodeId,
        bounds: Rect,
        children: &[SemanticNodeId],
        hidden: Option<bool>,
    ) -> bool {
        let Some(retained) = self.nodes.get_mut(id.0) else {
            return false;
        };
        let Some(old) = &mut retained.node else {
            return false;
        };
        let children_changed = old.children != children;
        let geometry_changed = old.bounds != bounds;
        let visibility_changed = hidden.is_some_and(|hidden| old.state.hidden != hidden);
        if !children_changed && !geometry_changed && !visibility_changed {
            return true;
        }
        old.bounds = bounds;
        if children_changed {
            if old.children.capacity() == 0 {
                // Most lists never change, so the first one gets no spare room.
                old.children = children.to_vec();
            } else {
                old.children.clear();
                old.children.extend_from_slice(children);
            }
        }
        if let Some(hidden) = hidden {
            old.state.hidden = hidden;
        }
        if children_changed || visibility_changed {
            self.diagnostics.property_updates += 1;
        }
        if geometry_changed {
            self.diagnostics.geometry_updates += 1;
        }
        self.diagnostics.nodes_updated += 1;
        self.diagnostics.revisions = self.diagnostics.revisions.wrapping_add(1);
        retained.changed_at = self.diagnostics.revisions;
        retained.exported_at = retained.changed_at;
        if children_changed || visibility_changed {
            retained.content_at = retained.changed_at;
        }
        self.block_revisions[id.0.index() as usize / 64] = retained.changed_at;
        true
    }

    pub fn remove(&mut self, id: SemanticNodeId) -> Option<SemanticNode> {
        let removed = self.nodes.remove(id.0)?;
        let Some(node) = removed.node else {
            self.parked -= 1;
            return None;
        };
        self.note_detached_node(id, &node);
        Some(node)
    }

    /// Temporarily unpublishes a node while reserving its live owner's ID.
    /// The caller must remove links to the returned node and its children.
    #[doc(hidden)]
    pub fn park(&mut self, id: SemanticNodeId) -> Option<SemanticNode> {
        let node = self.nodes.get_mut(id.0)?.node.take()?;
        self.parked += 1;
        self.note_detached_node(id, &node);
        Some(node)
    }

    /// Republishes a parked identity with freshly assembled properties.
    #[doc(hidden)]
    pub fn restore_parked(&mut self, id: SemanticNodeId, node: SemanticNode) -> bool {
        let Some(slot) = self.nodes.get_mut(id.0) else {
            return false;
        };
        if slot.node.is_some() {
            return false;
        }
        if node.state.focused {
            self.focused.insert(id.0);
        }
        self.parked -= 1;
        self.diagnostics.nodes_created += 1;
        self.diagnostics.revisions = self.diagnostics.revisions.wrapping_add(1);
        slot.changed_at = self.diagnostics.revisions;
        slot.exported_at = slot.changed_at;
        slot.content_at = slot.changed_at;
        self.block_revisions[id.0.index() as usize / 64] = slot.changed_at;
        slot.node = Some(SemanticNode { id, ..node });
        true
    }

    fn note_detached_node(&mut self, id: SemanticNodeId, node: &SemanticNode) {
        if node.state.focused {
            self.focused.remove(&id.0);
        }
        // Cover typical viewport churn with at most 2 KiB of IDs.
        const HISTORY_LIMIT: usize = 256;
        if self.detachments.len() == HISTORY_LIMIT {
            self.detachments.pop_front();
        }
        self.detachments.push_back(id);
        self.diagnostics.nodes_removed += 1;
        self.diagnostics.revisions = self.diagnostics.revisions.wrapping_add(1);
        self.roots.retain(|root| *root != id);
    }

    pub fn note_action(&mut self) {
        self.diagnostics.actions_received += 1;
    }
    pub fn note_native_update(&mut self) {
        self.diagnostics.native_updates += 1;
    }
    pub fn iter(&self) -> impl Iterator<Item = (SemanticNodeId, &SemanticNode)> {
        self.nodes
            .iter()
            .filter_map(|(id, retained)| Some((SemanticNodeId(id), retained.node.as_ref()?)))
    }

    /// The first focused live node in arena order.
    pub fn focused_node(&self) -> Option<SemanticNodeId> {
        self.focused.first().copied().map(SemanticNodeId)
    }

    /// Nodes inserted or changed after graph revision `revision`, in arena
    /// order. A projection last synchronized at `revision` reads these
    /// instead of copying and comparing the whole tree. For removals see
    /// [`Self::detachments_since`].
    pub fn changed_since(
        &self,
        revision: u64,
    ) -> impl Iterator<Item = (SemanticNodeId, &SemanticNode)> {
        self.block_revisions
            .iter()
            .enumerate()
            .filter(move |(_, latest)| **latest > revision)
            .flat_map(|(block, _)| {
                self.nodes
                    .iter_slots(block * 64..(block * 64).saturating_add(64))
            })
            .filter(move |(_, retained)| retained.changed_at > revision)
            .filter_map(|(id, retained)| Some((SemanticNodeId(id), retained.node.as_ref()?)))
    }

    /// Like [`Self::changed_since`], without nodes in which only framework
    /// tags changed. Tags never reach a platform, so its projection need not
    /// keep what it published to find that nothing else did.
    pub fn exported_since(
        &self,
        revision: u64,
    ) -> impl Iterator<Item = (SemanticNodeId, &SemanticNode)> {
        self.exports_and_moves_since(revision)
            .map(|(id, node, _)| (id, node))
    }

    /// [`Self::exported_since`], with whether nothing but the node's bounds
    /// changed since `revision`. A projection that published the node then
    /// need not compare or copy the rest of it.
    pub fn exports_and_moves_since(
        &self,
        revision: u64,
    ) -> impl Iterator<Item = (SemanticNodeId, &SemanticNode, bool)> {
        self.block_revisions
            .iter()
            .enumerate()
            .filter(move |(_, latest)| **latest > revision)
            .flat_map(|(block, _)| {
                self.nodes
                    .iter_slots(block * 64..(block * 64).saturating_add(64))
            })
            .filter(move |(_, retained)| retained.exported_at > revision)
            .filter_map(move |(id, retained)| {
                let only_moved = retained.content_at <= revision;
                Some((SemanticNodeId(id), retained.node.as_ref()?, only_moved))
            })
    }

    /// IDs removed or parked since a previous [`SemanticsDiagnostics::nodes_removed`]
    /// count on this tree, in chronological order. Parking and restoring can
    /// yield duplicate IDs or IDs that are live again. Check [`Self::node`]
    /// before retiring a published ID.
    ///
    /// Returns `None` if the count is ahead of this tree or predates its
    /// bounded history. In that case check all previously published IDs.
    pub fn detachments_since(
        &self,
        nodes_removed: u64,
    ) -> Option<impl Iterator<Item = SemanticNodeId> + '_> {
        let count =
            usize::try_from(self.diagnostics.nodes_removed.checked_sub(nodes_removed)?).ok()?;
        let start = self.detachments.len().checked_sub(count)?;
        Some(self.detachments.range(start..).copied())
    }

    #[must_use]
    pub fn debug_dump(&self) -> String {
        self.debug_dump_limited(usize::MAX, usize::MAX, usize::MAX)
    }

    /// Produces a deterministic diagnostic dump with hard node, depth, and
    /// text limits. Accessibility trees can be application-sized, so debug
    /// tooling must not recurse or allocate in proportion to an unbounded
    /// subtree. A truncation marker is included in the returned text when a
    /// limit is reached.
    #[must_use]
    pub fn debug_dump_bounded(&self, max_nodes: usize) -> String {
        self.debug_dump_limited(max_nodes, 256, 256)
    }

    /// Lower-level bounded dump used by retained diagnostics and visual
    /// debuggers that need a tighter label/depth budget.
    #[must_use]
    pub fn debug_dump_limited(
        &self,
        max_nodes: usize,
        max_depth: usize,
        max_text_chars: usize,
    ) -> String {
        self.debug_dump_limited_ordered(max_nodes, max_depth, max_text_chars, |_| None)
    }

    /// Runtime-owned paint order is optional and supplied only to the
    /// diagnostic. None uses the portable tree's existing traversal order.
    #[doc(hidden)]
    pub fn debug_dump_limited_ordered(
        &self,
        max_nodes: usize,
        max_depth: usize,
        max_text_chars: usize,
        children_in_order: impl Fn(Option<SemanticNodeId>) -> Option<Vec<SemanticNodeId>>,
    ) -> String {
        fn truncate(value: Option<&str>, max_chars: usize) -> Option<String> {
            let value = value?;
            if value.chars().count() <= max_chars {
                return Some(value.to_owned());
            }
            let mut result = value.chars().take(max_chars).collect::<String>();
            result.push('…');
            Some(result)
        }

        fn write_custom_action_labels(
            output: &mut String,
            indent: &str,
            actions: &[CustomSemanticsActionId],
            mut remaining: usize,
        ) {
            let mut wrote = false;
            'actions: for &id in actions {
                let Some(action) = CustomSemanticsAction::get_action(id) else {
                    continue;
                };
                let Some(label) = action.label() else {
                    continue; // An override has a hint, not a custom menu label.
                };
                let separator = if wrote {
                    ", "
                } else {
                    let _ = write!(output, "{indent}  customActions: ");
                    wrote = true;
                    ""
                };
                for ch in separator.chars().chain(label.chars()) {
                    if remaining == 0 {
                        output.push('…');
                        break 'actions;
                    }
                    output.push(ch);
                    remaining -= 1;
                }
            }
            if wrote {
                output.push('\n');
            }
        }

        // Visit the roots in logical order, then any other parentless node
        // (a hand-built graph may not declare them) in id order. Each node
        // still prints once under its first-visited parent.
        let mut output = String::new();
        let mut parented = std::collections::HashSet::new();
        for (_, node) in self.iter() {
            parented.extend(node.children.iter().copied());
        }
        let mut extra: Vec<SemanticNodeId> = self
            .iter()
            .map(|(id, _)| id)
            .filter(|id| !self.roots.contains(id) && !parented.contains(id))
            .collect();
        extra.sort_by_key(|id| id.0);
        let mut stack = Vec::new();
        for id in extra.into_iter().rev() {
            stack.push((id, 0usize, None));
        }
        let ordered_roots = children_in_order(None);
        for &root in ordered_roots.as_deref().unwrap_or(&self.roots).iter().rev() {
            stack.push((root, 0usize, None));
        }
        let mut visited = std::collections::HashSet::new();
        while let Some((id, depth, index_in_parent)) = stack.pop() {
            if visited.contains(&id) {
                continue;
            }
            let Some(node) = self.node(id) else { continue };
            if visited.len() >= max_nodes {
                output.push_str("… semantic dump truncated (node limit)\n");
                break;
            }
            if depth > max_depth {
                output.push_str(&format!(
                    "{}… semantic dump truncated (depth limit)\n",
                    "  ".repeat(max_depth.min(256))
                ));
                continue;
            }
            visited.insert(id);
            let indent = "  ".repeat(depth);
            let _ = write!(
                output,
                "{indent}{:?}#{:?} label={:?} value={:?} bounds=({:.1},{:.1},{:.1},{:.1}) focused={} actions={:?}",
                node.role,
                node.id,
                truncate(node.label.as_deref(), max_text_chars),
                truncate(node.value.as_deref(), max_text_chars),
                node.bounds.origin.x,
                node.bounds.origin.y,
                node.bounds.size.width,
                node.bounds.size.height,
                node.state.focused,
                node.actions,
            );
            if let Some(index) = node.state.item_index.or(index_in_parent) {
                let _ = write!(output, " indexInParent: {index}");
            }
            output.push('\n');
            if !node.state.blocked_user_actions.is_empty() {
                let _ = write!(output, "{indent}  blockedActions: ");
                let actions = node
                    .state
                    .blocked_user_actions
                    .iter()
                    .map(|action| match action {
                        SemanticActionKind::Activate => "tap".to_owned(),
                        SemanticActionKind::Increment => "increase".to_owned(),
                        SemanticActionKind::Decrement => "decrease".to_owned(),
                        other => {
                            let mut name = format!("{other:?}");
                            name[..1].make_ascii_lowercase();
                            name
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("🚫️, ")
                    + "🚫️";
                let mut chars = actions.chars();
                output.extend(chars.by_ref().take(max_text_chars));
                if chars.next().is_some() {
                    output.push('…');
                }
                output.push('\n');
            }
            if !node.tags().is_empty() {
                let mut names = node.tags().iter().enumerate().flat_map(|(index, tag)| {
                    let separator = if index == 0 { "" } else { ", " };
                    separator.chars().chain(tag.name().chars())
                });
                let _ = write!(output, "{indent}  tags: ");
                output.extend(names.by_ref().take(max_text_chars));
                if names.next().is_some() {
                    output.push('…');
                }
                output.push('\n');
            }
            if node.bounds.size.width == 0. || node.bounds.size.height == 0. {
                let _ = writeln!(output, "{indent}  invisible");
            }
            let validation = match node.state.effective_validation_result() {
                SemanticValidationResult::None => None,
                SemanticValidationResult::Valid => Some("valid"),
                SemanticValidationResult::Invalid => Some("invalid"),
            };
            if let Some(validation) = validation {
                let _ = writeln!(output, "{indent}  validationResult: {validation}");
            }
            write_custom_action_labels(
                &mut output,
                &indent,
                &node.state.custom_actions,
                max_text_chars,
            );
            let ordered_children = children_in_order(Some(id));
            let children = ordered_children.as_deref().unwrap_or(&node.children);
            for (index, &child) in children.iter().enumerate().rev() {
                stack.push((child, depth.saturating_add(1), Some(index)));
            }
        }
        output
    }
}
