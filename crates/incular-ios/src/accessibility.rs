//! What VoiceOver and other assistive technologies read, following Flutter's
//! `AccessibilityBridge` and `SemanticsObject`.
//!
//! UIKit asks one object per node. Those objects hold a node's number and ask
//! [`AccessibilityBridge`] for the rest, so everything here runs on any
//! system.

use incular_accessibility::{
    CustomSemanticsActionId, MobileAccessibilityProjection, MobileAccessibilityUpdate, Role,
    SemanticAction, SemanticActionKind, SemanticActionRequest, SemanticAnnotationFlag,
    SemanticNode, SemanticNodeId, SemanticScrollAxis, SemanticState, StringAttribute,
};
use incular_core::Rect;
use incular_mobile::accessibility::{MirrorChanges, SemanticMirror, SemanticTraits};
use incular_platform::SemanticsEvent;
use std::ops::{BitOr, BitOrAssign, Deref};

/// The view above the nodes.
pub use incular_mobile::accessibility::ROOT;

/// How far beyond the current place an endless list seems to go.
const ENDLESS_EXTENT: f64 = 1000.;

const SCROLLS: [SemanticActionKind; 4] = [
    SemanticActionKind::ScrollLeft,
    SemanticActionKind::ScrollRight,
    SemanticActionKind::ScrollUp,
    SemanticActionKind::ScrollDown,
];

/// UIKit's `UIAccessibilityTraits`, numbered by Incular.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ElementTraits(u16);

impl ElementTraits {
    pub const BUTTON: Self = Self(1);
    pub const LINK: Self = Self(1 << 1);
    pub const IMAGE: Self = Self(1 << 2);
    pub const SELECTED: Self = Self(1 << 3);
    pub const STATIC_TEXT: Self = Self(1 << 4);
    pub const NOT_ENABLED: Self = Self(1 << 5);
    pub const UPDATES_FREQUENTLY: Self = Self(1 << 6);
    pub const ADJUSTABLE: Self = Self(1 << 7);
    pub const HEADER: Self = Self(1 << 8);

    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    const fn when(self, condition: bool) -> Self {
        if condition { self } else { Self(0) }
    }
}

impl BitOr for ElementTraits {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

impl BitOrAssign for ElementTraits {
    fn bitor_assign(&mut self, other: Self) {
        *self = *self | other;
    }
}

/// The UIKit object that stands for a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ElementKind {
    Plain,
    /// Speaks like a `UISwitch`, whether it is a switch or a checkbox.
    Switch,
    /// A `UIScrollView`, which tells how far a list goes.
    Scroller,
    /// Edited through `UITextInput`.
    TextField,
}

/// One child in a container: a node, or the container of a node with
/// children of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContainerItem {
    Element(i32),
    Container(i32),
}

/// A text with instructions for the voice. Ranges count UTF-16 units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Speech<'a, T> {
    pub text: T,
    pub attributes: &'a [StringAttribute],
}

/// What to tell the assistive technology, in order.
#[derive(Clone, Debug, PartialEq)]
pub enum Notification {
    /// Another page is shown. A reader says its name.
    ScreenChanged(Option<String>),
    /// Nodes moved, came or went. A reader moves to the node, if any.
    LayoutChanged(Option<i32>),
    PageScrolled(Option<i32>),
    /// A polite announcement waits for what is being said.
    Announcement {
        text: String,
        polite: bool,
    },
}

/// What an update did to the elements.
#[derive(Debug, Default)]
pub struct ElementChanges {
    pub changed: Vec<i32>,
    pub removed: Vec<i32>,
    pub notifications: Vec<Notification>,
}

/// The size and place of a scroller's content, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollGeometry {
    pub frame: Rect,
    pub content: [f64; 2],
    pub offset: [f64; 2],
}

/// What an assistive technology does with an element.
#[derive(Clone, Debug, PartialEq)]
pub enum ElementAction {
    Activate,
    Increment,
    Decrement,
    Scroll(ScrollDirection),
    /// The two-finger scrub that closes things.
    Escape,
    Custom(CustomSemanticsActionId),
    ShowOnScreen,
    /// Full Keyboard Access scrolls to a place in points.
    ScrollTo {
        x: f64,
        y: f64,
    },
    GainFocus,
    LoseFocus,
}

/// `UIAccessibilityScrollDirection`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollDirection {
    Right,
    Left,
    Up,
    Down,
    Next,
    Previous,
}

impl ScrollDirection {
    /// The vertical directions name the way the scroll bar moves and semantic
    /// actions name the way a finger does; the horizontal ones agree.
    const fn action(self) -> SemanticAction {
        match self {
            Self::Right | Self::Previous => SemanticAction::ScrollRight,
            Self::Left | Self::Next => SemanticAction::ScrollLeft,
            Self::Up => SemanticAction::ScrollDown,
            Self::Down => SemanticAction::ScrollUp,
        }
    }
}

/// What follows from an action.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Performed {
    pub handled: bool,
    /// What the app's semantics should do.
    pub requests: Vec<SemanticActionRequest>,
}

/// One view's assistive technology state.
#[derive(Default)]
pub struct AccessibilityBridge {
    projection: Option<MobileAccessibilityProjection>,
    tree: SemanticMirror,
    /// The element the reader is on.
    focus: Option<i32>,
    /// The language of nodes that name none.
    locale: Option<String>,
}

impl AccessibilityBridge {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Turns the elements on while an assistive technology runs.
    pub fn set_enabled(&mut self, enabled: bool) {
        if enabled == self.projection.is_some() {
            return;
        }
        *self = Self {
            projection: enabled
                .then(|| MobileAccessibilityProjection::new().with_masked_passwords()),
            locale: self.locale.take(),
            ..Self::default()
        };
    }

    #[must_use]
    pub const fn is_enabled(&self) -> bool {
        self.projection.is_some()
    }

    /// Sets the app's language, a BCP-47 tag.
    pub fn set_locale(&mut self, locale: String) {
        self.locale = Some(locale);
    }

    /// The projection to bring up to date before [`Self::apply`].
    pub const fn projection(&mut self) -> Option<&mut MobileAccessibilityProjection> {
        self.projection.as_mut()
    }

    /// Takes over what changed in the semantic tree.
    pub fn apply(&mut self, update: MobileAccessibilityUpdate) -> ElementChanges {
        let MirrorChanges {
            changed,
            removed,
            shown_route,
            ..
        } = self.tree.apply(update);
        let mut notifications = Vec::new();
        let mut moved = !removed.is_empty();
        let mut scrolled = false;
        for (id, old) in &changed {
            let Some(node) = self.tree.node(*id) else {
                continue;
            };
            let old = old.as_deref();
            moved |= old.is_none_or(|old| old.bounds != node.bounds);
            scrolled |= old
                .and_then(|old| old.state.scroll_metrics)
                .zip(node.state.scroll_metrics)
                .is_some_and(|(old, new)| old.offset != new.offset);
            if node.state.live_region
                && old.is_none_or(|old| !old.state.live_region || old.label != node.label)
                && let Some(text) = said(&node.label)
            {
                notifications.push(Notification::Announcement {
                    text: text.to_owned(),
                    polite: true,
                });
            }
        }
        if let Some(route) = shown_route {
            notifications.push(Notification::ScreenChanged(
                self.tree.route_name(route, &label),
            ));
        }
        let next = self.next_focus();
        if moved {
            // Naming the element the reader is on would read it again.
            let target = next.filter(|_| shown_route.is_some() || next != self.focus);
            notifications.push(Notification::LayoutChanged(target));
        } else if scrolled {
            notifications.push(Notification::PageScrolled(next));
        }
        if let Some(focus) = self.focus
            && removed.contains(&focus)
        {
            self.focus = next;
        }
        ElementChanges {
            changed: changed.into_iter().map(|(id, _)| id).collect(),
            removed,
            notifications,
        }
    }

    /// Words an event a widget sent for the reader.
    #[must_use]
    pub fn report(
        &self,
        node: Option<SemanticNodeId>,
        event: SemanticsEvent,
    ) -> Option<Notification> {
        self.projection.as_ref()?;
        match event {
            SemanticsEvent::Announce(announcement) => Some(Notification::Announcement {
                text: announcement.message,
                polite: false,
            }),
            SemanticsEvent::Focus => Some(Notification::LayoutChanged(Some(self.id(node?)?))),
            _ => None,
        }
    }

    /// The number of the element that stands for `node`.
    #[must_use]
    pub fn id(&self, node: SemanticNodeId) -> Option<i32> {
        SemanticMirror::id(self.projection.as_ref()?.native_node_id(node)?)
    }

    /// Where the reader goes: the element it is on, or the first one inside.
    /// Nowhere when it is outside the app.
    fn next_focus(&self) -> Option<i32> {
        let focus = self.focus?;
        let from = if self.tree.get(focus).is_some() {
            focus
        } else {
            ROOT
        };
        self.first_element(from)
    }

    fn first_element(&self, from: i32) -> Option<i32> {
        if self.is_element(from) {
            return Some(from);
        }
        self.tree
            .children(from)
            .iter()
            .find_map(|&child| self.first_element(child))
    }

    #[must_use]
    pub fn kind(&self, id: i32) -> Option<ElementKind> {
        let node = self.tree.node(id)?;
        let state = &node.state;
        Some(if node.is_text_field() && !state.read_only {
            ElementKind::TextField
        } else if (state.checked.is_some() || state.toggled.is_some()) && !is_exclusive(node) {
            ElementKind::Switch
        } else if state.has_implicit_scrolling {
            ElementKind::Scroller
        } else {
            ElementKind::Plain
        })
    }

    /// The native view that stands for a node.
    #[must_use]
    pub fn platform_view(&self, id: i32) -> Option<u64> {
        self.tree.node(id)?.state.platform_view_id
    }

    /// Whether a reader stops at the element.
    #[must_use]
    pub fn is_element(&self, id: i32) -> bool {
        self.tree.node(id).is_some_and(Self::is_explored)
    }

    /// Whether a finger exploring the screen stops at `node`.
    #[must_use]
    pub fn is_explored(node: &SemanticNode) -> bool {
        !node.flag(SemanticAnnotationFlag::ScopesRoute) && is_focusable(node)
    }

    /// Whether a scroller reports itself. Its size alone makes it an element
    /// for UI tests, but VoiceOver would stop at a list without a name.
    #[must_use]
    pub fn is_scroller_element(&self, id: i32, voice_over: bool) -> bool {
        if voice_over {
            return self.label(id).is_some();
        }
        self.is_element(id)
            || self.scroll_geometry(id).is_some_and(|scroll| {
                let Rect { size, .. } = scroll.frame;
                scroll.content[0] > f64::from(size.width)
                    || scroll.content[1] > f64::from(size.height)
            })
    }

    /// What the container of `id` holds: the node itself, then its children.
    #[must_use]
    pub fn items(&self, id: i32) -> Vec<ContainerItem> {
        let itself = (id != ROOT).then_some(ContainerItem::Element(id));
        let children = self.tree.children(id).iter().map(|&child| {
            if self.has_children(child) {
                ContainerItem::Container(child)
            } else {
                ContainerItem::Element(child)
            }
        });
        itself.into_iter().chain(children).collect()
    }

    #[must_use]
    pub fn has_children(&self, id: i32) -> bool {
        !self.tree.children(id).is_empty()
    }

    /// The nodes inside `id`, in reading order.
    #[must_use]
    pub fn children(&self, id: i32) -> &[i32] {
        self.tree.children(id)
    }

    /// The node around `id`, [`ROOT`] for an outermost one.
    #[must_use]
    pub fn parent(&self, id: i32) -> Option<i32> {
        self.tree.get(id).map(|node| node.parent)
    }

    /// The nearest scroller around `id`.
    #[must_use]
    pub fn scroller_around(&self, id: i32) -> Option<i32> {
        let parent = self.parent(id).filter(|&parent| parent != ROOT)?;
        if self.kind(parent) == Some(ElementKind::Scroller) {
            return Some(parent);
        }
        self.scroller_around(parent)
    }

    /// The node's place in the view, or `None` for one that is scrolled away.
    #[must_use]
    pub fn frame(&self, id: i32) -> Option<Rect> {
        self.tree
            .node(id)
            .filter(|node| !node.state.hidden)
            .map(|node| node.bounds)
    }

    #[must_use]
    pub fn label(&self, id: i32) -> Option<Speech<'_, String>> {
        let node = self.tree.node(id)?;
        Some(Speech {
            text: label(node)?,
            attributes: &node.text_attributes().label,
        })
    }

    #[must_use]
    pub fn hint(&self, id: i32) -> Option<Speech<'_, &str>> {
        let node = self.tree.node(id)?;
        Some(Speech {
            text: said(&node.description)?,
            attributes: &node.text_attributes().hint,
        })
    }

    /// The value, or "1" and "0" for what is on or off. Radio buttons have
    /// none, as in UIKit.
    #[must_use]
    pub fn value(&self, id: i32) -> Option<Speech<'_, &str>> {
        let node = self.tree.node(id)?;
        if let Some(text) = said(&node.value) {
            return Some(Speech {
                text,
                attributes: &node.text_attributes().value,
            });
        }
        let on = (!is_exclusive(node)).then(|| on(&node.state)).flatten()?;
        Some(Speech {
            text: if on { "1" } else { "0" },
            attributes: &[],
        })
    }

    /// Whether a switch is on, and whether it can change.
    #[must_use]
    pub fn switch(&self, id: i32) -> Option<(bool, bool)> {
        let state = &self.tree.node(id)?.state;
        Some((on(state)?, state.enabled_state() != Some(false)))
    }

    #[must_use]
    pub fn identifier(&self, id: i32) -> Option<&str> {
        said(&self.tree.node(id)?.state.identifier)
    }

    /// The language to read the element in, a BCP-47 tag.
    #[must_use]
    pub fn language(&self, id: i32) -> Option<&str> {
        said(&self.tree.node(id)?.state.locale).or(self.locale.as_deref())
    }

    #[must_use]
    pub fn traits(&self, id: i32) -> ElementTraits {
        let Some(node) = self.tree.node(id) else {
            return ElementTraits::default();
        };
        let state = &node.state;
        let is_link = node.role == Role::Link || node.flag(SemanticAnnotationFlag::Link);
        let is_button = node.role == Role::Button || node.flag(SemanticAnnotationFlag::Button);
        let is_heading =
            node.role == Role::Heading || state.heading_level.is_some_and(|level| level > 0);
        let traits = ElementTraits::ADJUSTABLE.when(node.is_adjustable())
            | ElementTraits::BUTTON
                .when(is_button || state.checked.is_some() || state.toggled.is_some())
            | ElementTraits::SELECTED.when(state.selected)
            | ElementTraits::NOT_ENABLED.when(state.enabled_state() == Some(false))
            | ElementTraits::HEADER.when(is_heading)
            | ElementTraits::IMAGE.when(node.is_image())
            | ElementTraits::UPDATES_FREQUENTLY.when(state.live_region)
            | ElementTraits::LINK.when(is_link);
        let is_text = traits == ElementTraits::default()
            && !self.has_children(id)
            && !node.is_text_field()
            && label(node).is_some();
        traits | ElementTraits::STATIC_TEXT.when(is_text)
    }

    /// Whether the element does anything, which Switch Control skips it for.
    #[must_use]
    pub fn responds_to_user(&self, id: i32) -> bool {
        self.tree.node(id).is_some_and(|node| {
            let of_the_reader = |action: &SemanticActionKind| {
                matches!(
                    action,
                    SemanticActionKind::DidGainAccessibilityFocus
                        | SemanticActionKind::DidLoseAccessibilityFocus
                        | SemanticActionKind::ShowOnScreen
                )
            };
            !node.state.accessibility_focus_block_type.blocks_focus()
                && (node.actions.iter().any(|action| !of_the_reader(action))
                    || !node.state.custom_actions.is_empty())
        })
    }

    /// Whether Full Keyboard Access can stop at the element.
    #[must_use]
    pub fn takes_key_focus(&self, id: i32) -> bool {
        self.tree
            .node(id)
            .is_some_and(|node| !node.state.hidden && node.does(SemanticActionKind::Activate))
    }

    /// Whether the app's input focus is on the element.
    #[must_use]
    pub fn has_input_focus(&self, id: i32) -> bool {
        self.tree
            .node(id)
            .is_some_and(SemanticTraits::has_input_focus)
    }

    /// The text field with the input focus.
    #[must_use]
    pub fn focused_field(&self, among: &[i32]) -> Option<i32> {
        among
            .iter()
            .copied()
            .find(|&id| self.kind(id) == Some(ElementKind::TextField) && self.has_input_focus(id))
    }

    /// The text of a field, and its selection in UTF-16 units.
    #[must_use]
    pub fn field_text(&self, id: i32) -> Option<(&str, [i32; 2])> {
        let node = self.tree.node(id)?;
        Some((
            node.value.as_deref().unwrap_or_default(),
            node.text_selection().unwrap_or_default(),
        ))
    }

    /// The named actions of the element. iOS cannot rename a standard one.
    #[must_use]
    pub fn custom_actions(&self, id: i32) -> Vec<(CustomSemanticsActionId, String)> {
        self.tree.node(id).map_or_else(Vec::new, |node| {
            node.custom_actions()
                .filter_map(|(id, action)| Some((id, action.label()?.to_owned())))
                .collect()
        })
    }

    /// The scroll view that stands for a list. iOS offers to scroll one whose
    /// content is larger than its frame.
    #[must_use]
    pub fn scroll_geometry(&self, id: i32) -> Option<ScrollGeometry> {
        let node = self.tree.node(id)?;
        let size = node.bounds.size;
        let mut content = [f64::from(size.width), f64::from(size.height)];
        let mut offset = [0.; 2];
        if let Some(metrics) = node.state.scroll_metrics {
            let axis = usize::from(metrics.axis == SemanticScrollAxis::Vertical);
            offset[axis] = metrics.offset;
            content[axis] += if metrics.maximum.is_finite() {
                metrics.maximum
            } else {
                metrics.offset + ENDLESS_EXTENT
            };
        }
        Some(ScrollGeometry {
            frame: node.bounds,
            content,
            offset,
        })
    }

    pub fn perform(&mut self, id: i32, action: ElementAction) -> Performed {
        let Some(node) = self.tree.get(id).map(|node| node.semantic.clone()) else {
            return Performed::default();
        };
        let action = match action {
            // Without this, VoiceOver taps the middle of the slider.
            ElementAction::Activate
                if node.is_slider() && !node.does(SemanticActionKind::Activate) =>
            {
                return Performed {
                    handled: true,
                    ..Performed::default()
                };
            }
            ElementAction::Activate => SemanticAction::Activate,
            ElementAction::Increment => SemanticAction::Increment,
            ElementAction::Decrement => SemanticAction::Decrement,
            ElementAction::Scroll(direction) => direction.action(),
            ElementAction::Escape => SemanticAction::Dismiss,
            ElementAction::Custom(id) => SemanticAction::Custom(id),
            ElementAction::ShowOnScreen => SemanticAction::ShowOnScreen,
            ElementAction::ScrollTo { x, y } => SemanticAction::ScrollToOffset { x, y },
            ElementAction::GainFocus => {
                self.focus = Some(id);
                let mut requests = Vec::new();
                if node.state.hidden || node.is_header() {
                    requests.extend(self.request(id, SemanticAction::ShowOnScreen));
                }
                requests.extend(self.request(id, SemanticAction::DidGainAccessibilityFocus));
                return Performed {
                    handled: true,
                    requests,
                };
            }
            ElementAction::LoseFocus => {
                if self.focus == Some(id) {
                    self.focus = None;
                }
                return Performed {
                    handled: true,
                    requests: self
                        .request(id, SemanticAction::DidLoseAccessibilityFocus)
                        .into_iter()
                        .collect(),
                };
            }
        };
        let requests: Vec<_> = self.request(id, action).into_iter().collect();
        // The value the app is about to show, for VoiceOver to say at once.
        let adjusted = self
            .projection
            .as_mut()
            .and_then(MobileAccessibilityProjection::take_optimistic_update);
        for node in adjusted.into_iter().flat_map(|update| update.nodes) {
            self.tree.edit(id, |shown| shown.clone_from(&node.semantic));
        }
        Performed {
            handled: !requests.is_empty(),
            requests,
        }
    }

    /// The action for the app, if its live node still supports it.
    fn request(&mut self, id: i32, action: SemanticAction) -> Option<SemanticActionRequest> {
        self.projection
            .as_mut()?
            .translate_action(u64::try_from(id).ok()?, action)
    }
}

fn said<T: Deref<Target = str>>(text: &Option<T>) -> Option<&str> {
    text.as_deref().filter(|text| !text.is_empty())
}

/// The label, and the tooltip on a line of its own.
fn label(node: &SemanticNode) -> Option<String> {
    match (said(&node.label), said(&node.state.tooltip)) {
        (Some(label), Some(tooltip)) => Some(format!("{label}\n{tooltip}")),
        (label, tooltip) => label.or(tooltip).map(str::to_owned),
    }
}

fn on(state: &SemanticState) -> Option<bool> {
    state
        .toggled
        .or(state.checked.map(|checked| checked.is_checked()))
}

/// Whether it is one of several of which one is chosen.
fn is_exclusive(node: &SemanticNode) -> bool {
    node.role == Role::Radio || node.flag(SemanticAnnotationFlag::MutuallyExclusiveGroup)
}

/// A node in a list that is scrolled away stays a target, which VoiceOver
/// brings on screen.
fn is_focusable(node: &SemanticNode) -> bool {
    (node.state.has_implicit_scrolling && node.state.hidden)
        || said(&node.label).is_some()
        || said(&node.value).is_some()
        || said(&node.description).is_some()
        || node.actions.iter().any(|action| !SCROLLS.contains(action))
}
