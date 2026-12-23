//! Retained adapters for Flutter's raw pointer widgets.
//!
//! The public descriptors in this module are immutable widget values. Their
//! mutable state (hover sets, pointer routes, tap-region membership, and raw
//! recognizers) lives in `WidgetTree`, which gives updates and unmounts the
//! same lifecycle boundary as every other retained element.

use crate::util::same_rc;
use std::{any::Any, cell::Cell, fmt, rc::Rc};

pub use incular_core::TrackpadGesture;
pub use incular_gestures::{
    ErasedGestureRecognizerFactory, GestureRecognizer, GestureRecognizerFactory,
    GestureRecognizerFactoryError, GestureRecognizerFactoryWithHandlers, MouseCursor,
    PointerDeviceKind, PointerPanZoomEvent, RawPointerEvent, RoutedPointerEvent,
};

use crate::{Widget, WidgetKind};
use crate::{
    gestures::HitTestBehavior,
    tree::{GestureSemanticPolicy, WidgetType},
};
use incular_core::WindowResizeDirection;
use incular_semantics::SemanticActionKind;

/// Framework-internal native window interaction selected by a retained hit
/// region. Runtime consumes this through `incular_widgets::internal`.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WindowInteraction {
    Move,
    Resize(WindowResizeDirection),
}

/// One raw trackpad pan/zoom event and its coordinates on the captured
/// listener path. Global fields retain the embedder's absolute sample.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointerPanZoomDetails {
    pub event: PointerPanZoomEvent,
    pub pan_delta: incular_core::Offset,
    pub local_position: incular_core::Offset,
    pub local_pan: incular_core::Offset,
    pub local_pan_delta: incular_core::Offset,
}

/// Callback set used by [`Listener`].
#[derive(Clone, Default)]
pub struct ListenerCallbacks {
    pub on_pointer_down: Option<Rc<dyn Fn(RawPointerEvent)>>,
    pub on_pointer_move: Option<Rc<dyn Fn(RawPointerEvent)>>,
    pub on_pointer_up: Option<Rc<dyn Fn(RawPointerEvent)>>,
    pub on_pointer_hover: Option<Rc<dyn Fn(RawPointerEvent)>>,
    pub on_pointer_cancel: Option<Rc<dyn Fn(RawPointerEvent)>>,
    pub on_pointer_signal: Option<Rc<dyn Fn(RawPointerEvent)>>,
    pub on_pointer_pan_zoom_start: Option<Rc<dyn Fn(PointerPanZoomDetails)>>,
    pub on_pointer_pan_zoom_update: Option<Rc<dyn Fn(PointerPanZoomDetails)>>,
    pub on_pointer_pan_zoom_end: Option<Rc<dyn Fn(PointerPanZoomDetails)>>,
    pub on_trackpad_gesture: Option<Rc<dyn Fn(TrackpadGesture)>>,
}

/// Callback set used by [`MouseRegion`].
#[derive(Clone, Default)]
pub struct MouseRegionCallbacks {
    pub on_enter: Option<Rc<dyn Fn(RawPointerEvent)>>,
    pub on_exit: Option<Rc<dyn Fn(RawPointerEvent)>>,
    pub on_hover: Option<Rc<dyn Fn(RawPointerEvent)>>,
}

/// A mouse tracker's enter/exit callbacks and cursor, independent of box
/// layout and hover callbacks. Clones keep the annotation's diagnostic ID.
#[derive(Clone)]
pub struct MouseTrackerAnnotation {
    id: u64,
    enter: Option<Rc<dyn Fn(RawPointerEvent)>>,
    exit: Option<Rc<dyn Fn(RawPointerEvent)>>,
    cursor: MouseCursor,
}

impl Default for MouseTrackerAnnotation {
    fn default() -> Self {
        Self::new()
    }
}

impl MouseTrackerAnnotation {
    #[must_use]
    pub fn new() -> Self {
        static IDS: incular_core::IdGenerator = incular_core::IdGenerator::new();
        Self {
            id: IDS.next(),
            enter: None,
            exit: None,
            cursor: MouseCursor::Defer,
        }
    }

    #[must_use]
    pub fn on_enter(mut self, callback: impl Fn(RawPointerEvent) + 'static) -> Self {
        self.enter = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn on_exit(mut self, callback: impl Fn(RawPointerEvent) + 'static) -> Self {
        self.exit = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn cursor(mut self, cursor: MouseCursor) -> Self {
        self.cursor = cursor;
        self
    }

    /// Five-hex-digit identity code used by the diagnostic description.
    #[must_use]
    pub const fn short_id(&self) -> u64 {
        self.id & 0xfffff
    }
}

impl fmt::Display for MouseTrackerAnnotation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let callbacks = match (self.enter.is_some(), self.exit.is_some()) {
            (true, true) => "[enter, exit]",
            (true, false) => "[enter]",
            (false, true) => "[exit]",
            (false, false) => "<none>",
        };
        write!(
            f,
            "MouseTrackerAnnotation#{:05x}(callbacks: {callbacks}",
            self.short_id()
        )?;
        if let Some(cursor) = mouse_cursor_diagnostic(self.cursor) {
            write!(f, ", {cursor}")?;
        }
        f.write_str(")")
    }
}

impl fmt::Debug for MouseTrackerAnnotation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

/// Callback set used by [`TapRegion`] and [`TextFieldTapRegion`].
#[derive(Clone, Default)]
pub struct TapRegionCallbacks {
    pub on_tap_inside: Option<Rc<dyn Fn(RawPointerEvent)>>,
    pub on_tap_outside: Option<Rc<dyn Fn(RawPointerEvent)>>,
    pub on_tap_up_inside: Option<Rc<dyn Fn(RawPointerEvent)>>,
    pub on_tap_up_outside: Option<Rc<dyn Fn(RawPointerEvent)>>,
}

/// The current-route aspect published by the navigation host without a
/// dependency from Widgets back to Navigation.
#[doc(hidden)]
#[derive(Clone, Copy)]
pub struct TapRegionRouteCurrent(pub bool);

/// Identity used to group tap regions. Flutter accepts arbitrary object
/// identity; Rust callers get explicit, hashable identities that can be
/// shared by value across rebuilt widget descriptions.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub enum TapRegionGroupId {
    Named(String),
    Numeric(u64),
    /// The default group used by [`TextFieldTapRegion`].
    #[default]
    TextField,
}

impl TapRegionGroupId {
    #[must_use]
    pub fn named(value: impl Into<String>) -> Self {
        Self::Named(value.into())
    }

    #[must_use]
    pub const fn numeric(value: u64) -> Self {
        Self::Numeric(value)
    }

    #[must_use]
    pub const fn text_field() -> Self {
        Self::TextField
    }
}

impl From<&str> for TapRegionGroupId {
    fn from(value: &str) -> Self {
        Self::Named(value.to_owned())
    }
}

impl From<String> for TapRegionGroupId {
    fn from(value: String) -> Self {
        Self::Named(value)
    }
}

impl From<u64> for TapRegionGroupId {
    fn from(value: u64) -> Self {
        Self::Numeric(value)
    }
}

/// Internal immutable descriptor stored in a `WidgetKind`.
#[derive(Clone)]
pub enum RawInputKind {
    Listener {
        callbacks: ListenerCallbacks,
        on_routed_pointer: Option<Rc<dyn Fn(RoutedPointerEvent)>>,
        behavior: HitTestBehavior,
    },
    RawGestureDetector {
        factories: Vec<ErasedGestureRecognizerFactory>,
        semantics: Option<Rc<SemanticsGestureDelegate>>,
        behavior: HitTestBehavior,
        behavior_explicit: bool,
        exclude_from_semantics: bool,
    },
    MouseRegion {
        callbacks: MouseRegionCallbacks,
        cursor: MouseCursor,
        opaque: bool,
        behavior: Option<HitTestBehavior>,
        tooltip_exclusive: bool,
    },
    TapRegion {
        callbacks: TapRegionCallbacks,
        enabled: bool,
        behavior: HitTestBehavior,
        group_id: Option<TapRegionGroupId>,
        consume_outside_taps: bool,
    },
    TapRegionSurface,
    TextFieldTapRegion {
        callbacks: TapRegionCallbacks,
        enabled: bool,
        behavior: HitTestBehavior,
        group_id: TapRegionGroupId,
        consume_outside_taps: bool,
    },
    WindowDragRegion,
    WindowResizeRegion {
        direction: WindowResizeDirection,
    },
    /// Flutter's `RenderMetaData`: a value hit testing reports.
    MetaData {
        data: Rc<dyn Any>,
        behavior: HitTestBehavior,
    },
}

impl RawInputKind {
    pub(crate) const fn type_(&self) -> WidgetType {
        match self {
            Self::Listener { .. } => WidgetType::Listener,
            Self::RawGestureDetector { .. } => WidgetType::RawGestureDetector,
            Self::MouseRegion { .. } => WidgetType::MouseRegion,
            Self::TapRegion { .. } => WidgetType::TapRegion,
            Self::TapRegionSurface => WidgetType::TapRegionSurface,
            Self::TextFieldTapRegion { .. } => WidgetType::TextFieldTapRegion,
            Self::WindowDragRegion => WidgetType::WindowDragRegion,
            Self::WindowResizeRegion { .. } => WidgetType::WindowResizeRegion,
            Self::MetaData { .. } => WidgetType::MetaData,
        }
    }

    pub(crate) const fn hit_test_behavior(&self) -> HitTestBehavior {
        match self {
            Self::Listener { behavior, .. }
            | Self::RawGestureDetector { behavior, .. }
            | Self::TapRegion { behavior, .. }
            | Self::TextFieldTapRegion { behavior, .. }
            | Self::MetaData { behavior, .. } => *behavior,
            Self::MouseRegion {
                behavior: Some(behavior),
                ..
            } => *behavior,
            // Flutter's `RenderMouseRegion` defaults to `HitTestBehavior.opaque`
            // regardless of its `opaque` flag.
            Self::MouseRegion { behavior: None, .. } => HitTestBehavior::Opaque,
            Self::TapRegionSurface | Self::WindowDragRegion | Self::WindowResizeRegion { .. } => {
                HitTestBehavior::DeferToChild
            }
        }
    }

    pub(crate) const fn is_tooltip_region(&self) -> bool {
        matches!(
            self,
            Self::MouseRegion {
                tooltip_exclusive: true,
                ..
            }
        )
    }

    /// The `opaque` flag of a [`MouseRegion`], which decides whether it
    /// absorbs the pointer for regions behind it (Flutter
    /// `RenderMouseRegion.opaque`). Other raw inputs have no such flag.
    pub(crate) const fn mouse_region_opaque(&self) -> Option<bool> {
        match self {
            Self::MouseRegion { opaque, .. } => Some(*opaque),
            _ => None,
        }
    }

    pub(crate) const fn is_enabled(&self) -> bool {
        match self {
            Self::TapRegion { enabled, .. } | Self::TextFieldTapRegion { enabled, .. } => *enabled,
            _ => true,
        }
    }

    pub(crate) fn factory_map(&self) -> Option<&[ErasedGestureRecognizerFactory]> {
        match self {
            Self::RawGestureDetector { factories, .. } => Some(factories),
            _ => None,
        }
    }
}

impl fmt::Debug for ListenerCallbacks {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ListenerCallbacks")
            .field("on_pointer_down", &self.on_pointer_down.is_some())
            .field("on_pointer_move", &self.on_pointer_move.is_some())
            .field("on_pointer_up", &self.on_pointer_up.is_some())
            .field("on_pointer_hover", &self.on_pointer_hover.is_some())
            .field("on_pointer_cancel", &self.on_pointer_cancel.is_some())
            .field("on_pointer_signal", &self.on_pointer_signal.is_some())
            .field(
                "on_pointer_pan_zoom_start",
                &self.on_pointer_pan_zoom_start.is_some(),
            )
            .field(
                "on_pointer_pan_zoom_update",
                &self.on_pointer_pan_zoom_update.is_some(),
            )
            .field(
                "on_pointer_pan_zoom_end",
                &self.on_pointer_pan_zoom_end.is_some(),
            )
            .field("on_trackpad_gesture", &self.on_trackpad_gesture.is_some())
            .finish()
    }
}

impl fmt::Debug for MouseRegionCallbacks {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("MouseRegionCallbacks")
            .field("on_enter", &self.on_enter.is_some())
            .field("on_exit", &self.on_exit.is_some())
            .field("on_hover", &self.on_hover.is_some())
            .finish()
    }
}

impl fmt::Debug for TapRegionCallbacks {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("TapRegionCallbacks")
            .field("on_tap_inside", &self.on_tap_inside.is_some())
            .field("on_tap_outside", &self.on_tap_outside.is_some())
            .field("on_tap_up_inside", &self.on_tap_up_inside.is_some())
            .field("on_tap_up_outside", &self.on_tap_up_outside.is_some())
            .finish()
    }
}

fn listener_callbacks_eq(left: &ListenerCallbacks, right: &ListenerCallbacks) -> bool {
    same_rc(&left.on_pointer_down, &right.on_pointer_down)
        && same_rc(&left.on_pointer_move, &right.on_pointer_move)
        && same_rc(&left.on_pointer_up, &right.on_pointer_up)
        && same_rc(&left.on_pointer_hover, &right.on_pointer_hover)
        && same_rc(&left.on_pointer_cancel, &right.on_pointer_cancel)
        && same_rc(&left.on_pointer_signal, &right.on_pointer_signal)
        && same_rc(
            &left.on_pointer_pan_zoom_start,
            &right.on_pointer_pan_zoom_start,
        )
        && same_rc(
            &left.on_pointer_pan_zoom_update,
            &right.on_pointer_pan_zoom_update,
        )
        && same_rc(
            &left.on_pointer_pan_zoom_end,
            &right.on_pointer_pan_zoom_end,
        )
        && same_rc(&left.on_trackpad_gesture, &right.on_trackpad_gesture)
}

fn mouse_callbacks_eq(left: &MouseRegionCallbacks, right: &MouseRegionCallbacks) -> bool {
    same_rc(&left.on_enter, &right.on_enter)
        && same_rc(&left.on_exit, &right.on_exit)
        && same_rc(&left.on_hover, &right.on_hover)
}

fn tap_callbacks_eq(left: &TapRegionCallbacks, right: &TapRegionCallbacks) -> bool {
    same_rc(&left.on_tap_inside, &right.on_tap_inside)
        && same_rc(&left.on_tap_outside, &right.on_tap_outside)
        && same_rc(&left.on_tap_up_inside, &right.on_tap_up_inside)
        && same_rc(&left.on_tap_up_outside, &right.on_tap_up_outside)
}

impl PartialEq for RawInputKind {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::MetaData {
                    data: left,
                    behavior: left_behavior,
                },
                Self::MetaData {
                    data: right,
                    behavior: right_behavior,
                },
            ) => left_behavior == right_behavior && Rc::ptr_eq(left, right),
            (
                Self::Listener {
                    callbacks: left,
                    on_routed_pointer: left_route,
                    behavior: left_behavior,
                },
                Self::Listener {
                    callbacks: right,
                    on_routed_pointer: right_route,
                    behavior: right_behavior,
                },
            ) => {
                left_behavior == right_behavior
                    && same_rc(left_route, right_route)
                    && listener_callbacks_eq(left, right)
            }
            (
                Self::RawGestureDetector {
                    factories: left,
                    semantics: left_semantics,
                    behavior: left_behavior,
                    behavior_explicit: left_explicit,
                    exclude_from_semantics: left_exclude,
                },
                Self::RawGestureDetector {
                    factories: right,
                    semantics: right_semantics,
                    behavior: right_behavior,
                    behavior_explicit: right_explicit,
                    exclude_from_semantics: right_exclude,
                },
            ) => {
                left_behavior == right_behavior
                    && left_explicit == right_explicit
                    && left_exclude == right_exclude
                    && left_semantics == right_semantics
                    && left.len() == right.len()
                    && left.iter().zip(right).all(|(left, right)| {
                        left.type_id() == right.type_id() && left.ptr_eq(right)
                    })
            }
            (
                Self::MouseRegion {
                    callbacks: left,
                    cursor: left_cursor,
                    opaque: left_opaque,
                    behavior: left_behavior,
                    tooltip_exclusive: left_tooltip,
                },
                Self::MouseRegion {
                    callbacks: right,
                    cursor: right_cursor,
                    opaque: right_opaque,
                    behavior: right_behavior,
                    tooltip_exclusive: right_tooltip,
                },
            ) => {
                left_cursor == right_cursor
                    && left_opaque == right_opaque
                    && left_behavior == right_behavior
                    && left_tooltip == right_tooltip
                    && mouse_callbacks_eq(left, right)
            }
            (
                Self::TapRegion {
                    callbacks: left,
                    enabled: left_enabled,
                    behavior: left_behavior,
                    group_id: left_group,
                    consume_outside_taps: left_consume,
                },
                Self::TapRegion {
                    callbacks: right,
                    enabled: right_enabled,
                    behavior: right_behavior,
                    group_id: right_group,
                    consume_outside_taps: right_consume,
                },
            ) => {
                left_enabled == right_enabled
                    && left_behavior == right_behavior
                    && left_group == right_group
                    && left_consume == right_consume
                    && tap_callbacks_eq(left, right)
            }
            (Self::TapRegionSurface, Self::TapRegionSurface) => true,
            (Self::WindowDragRegion, Self::WindowDragRegion) => true,
            (
                Self::WindowResizeRegion { direction: left },
                Self::WindowResizeRegion { direction: right },
            ) => left == right,
            (
                Self::TextFieldTapRegion {
                    callbacks: left,
                    enabled: left_enabled,
                    behavior: left_behavior,
                    group_id: left_group,
                    consume_outside_taps: left_consume,
                },
                Self::TextFieldTapRegion {
                    callbacks: right,
                    enabled: right_enabled,
                    behavior: right_behavior,
                    group_id: right_group,
                    consume_outside_taps: right_consume,
                },
            ) => {
                left_enabled == right_enabled
                    && left_behavior == right_behavior
                    && left_group == right_group
                    && left_consume == right_consume
                    && tap_callbacks_eq(left, right)
            }
            _ => false,
        }
    }
}

impl fmt::Debug for RawInputKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::Listener { .. } => "Listener",
            Self::RawGestureDetector { .. } => "RawGestureDetector",
            Self::MouseRegion { .. } => "MouseRegion",
            Self::TapRegion { .. } => "TapRegion",
            Self::TapRegionSurface => "TapRegionSurface",
            Self::TextFieldTapRegion { .. } => "TextFieldTapRegion",
            Self::WindowDragRegion => "WindowDragRegion",
            Self::WindowResizeRegion { .. } => "WindowResizeRegion",
            Self::MetaData { .. } => "MetaData",
        };
        formatter.write_str(name)
    }
}

/// Read-only render diagnostics for a pointer listener. Descriptors
/// report missing layout data until the retained tree lays them out.
#[derive(Clone, Debug, PartialEq)]
pub struct PointerListenerDiagnostics {
    pub parent_offset: Option<incular_core::Offset>,
    pub constraints: Option<incular_config::Constraints>,
    pub size: Option<incular_core::Size>,
    pub behavior: HitTestBehavior,
    pub listeners: Vec<&'static str>,
}

impl PointerListenerDiagnostics {
    pub(crate) fn for_listener(
        callbacks: &ListenerCallbacks,
        behavior: HitTestBehavior,
        has_routed_pointer: bool,
    ) -> Self {
        let listeners = [
            (
                has_routed_pointer || callbacks.on_pointer_down.is_some(),
                "down",
            ),
            (
                has_routed_pointer || callbacks.on_pointer_move.is_some(),
                "move",
            ),
            (
                has_routed_pointer || callbacks.on_pointer_up.is_some(),
                "up",
            ),
            (
                has_routed_pointer || callbacks.on_pointer_hover.is_some(),
                "hover",
            ),
            (
                has_routed_pointer || callbacks.on_pointer_cancel.is_some(),
                "cancel",
            ),
            (
                callbacks.on_pointer_pan_zoom_start.is_some(),
                "panZoomStart",
            ),
            (
                callbacks.on_pointer_pan_zoom_update.is_some(),
                "panZoomUpdate",
            ),
            (callbacks.on_pointer_pan_zoom_end.is_some(), "panZoomEnd"),
            (
                has_routed_pointer || callbacks.on_pointer_signal.is_some(),
                "signal",
            ),
            (callbacks.on_trackpad_gesture.is_some(), "trackpadGesture"),
        ]
        .into_iter()
        .filter_map(|(set, name)| set.then_some(name))
        .collect();
        Self {
            parent_offset: None,
            constraints: None,
            size: None,
            behavior,
            listeners,
        }
    }

    /// Info-level properties in Flutter's listener diagnostic order.
    #[must_use]
    pub fn properties(&self) -> [String; 5] {
        raw_pointer_properties(
            self.parent_offset,
            self.constraints,
            self.size,
            self.behavior,
            &self.listeners,
        )
    }
}

fn raw_pointer_properties(
    offset: Option<incular_core::Offset>,
    constraints: Option<incular_config::Constraints>,
    size: Option<incular_core::Size>,
    behavior: HitTestBehavior,
    listeners: &[&str],
) -> [String; 5] {
    fn value<T: fmt::Debug>(name: &str, value: Option<T>) -> String {
        value.map_or_else(|| format!("{name}: MISSING"), |v| format!("{name}: {v:?}"))
    }
    let behavior = hit_test_behavior_name(behavior);
    let listeners = if listeners.is_empty() {
        "<none>".to_owned()
    } else {
        listeners.join(", ")
    };
    [
        value("parentData", offset),
        value("constraints", constraints),
        value("size", size),
        format!("behavior: {behavior}"),
        format!("listeners: {listeners}"),
    ]
}

const fn hit_test_behavior_name(behavior: HitTestBehavior) -> &'static str {
    match behavior {
        HitTestBehavior::DeferToChild => "deferToChild",
        HitTestBehavior::Opaque => "opaque",
        HitTestBehavior::Translucent => "translucent",
    }
}

/// Raw pointer callbacks without a gesture arena.
#[derive(Clone, Default)]
pub struct Listener {
    callbacks: ListenerCallbacks,
    on_routed_pointer: Option<Rc<dyn Fn(RoutedPointerEvent)>>,
    behavior: HitTestBehavior,
    child: Option<Widget>,
}

impl Listener {
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            child: Some(child.into()),
            ..Self::default()
        }
    }

    /// Configuration diagnostics before this listener enters a render tree.
    #[must_use]
    pub fn render_diagnostics(&self) -> PointerListenerDiagnostics {
        PointerListenerDiagnostics::for_listener(
            &self.callbacks,
            self.behavior,
            self.on_routed_pointer.is_some(),
        )
    }

    #[must_use]
    pub fn without_child() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn child(mut self, child: impl Into<Widget>) -> Self {
        self.child = Some(child.into());
        self
    }

    #[must_use]
    pub fn behavior(mut self, behavior: HitTestBehavior) -> Self {
        self.behavior = behavior;
        self
    }

    /// Observes pointer down, move, up, cancel, hover and scroll/scale signals
    /// with their actual global-to-local hit test transform. Contacts keep
    /// the transform from the original down; hover and signals hit test anew.
    /// This runs after the corresponding event-specific callback, if any.
    /// Trackpad pan/zoom continues to use the separate pan/zoom callbacks.
    #[must_use]
    pub fn on_routed_pointer(mut self, callback: impl Fn(RoutedPointerEvent) + 'static) -> Self {
        self.on_routed_pointer = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn on_pointer_down(mut self, callback: impl Fn(RawPointerEvent) + 'static) -> Self {
        self.callbacks.on_pointer_down = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn on_pointer_move(mut self, callback: impl Fn(RawPointerEvent) + 'static) -> Self {
        self.callbacks.on_pointer_move = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn on_pointer_up(mut self, callback: impl Fn(RawPointerEvent) + 'static) -> Self {
        self.callbacks.on_pointer_up = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn on_pointer_hover(mut self, callback: impl Fn(RawPointerEvent) + 'static) -> Self {
        self.callbacks.on_pointer_hover = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn on_pointer_cancel(mut self, callback: impl Fn(RawPointerEvent) + 'static) -> Self {
        self.callbacks.on_pointer_cancel = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn on_pointer_signal(mut self, callback: impl Fn(RawPointerEvent) + 'static) -> Self {
        self.callbacks.on_pointer_signal = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn on_pointer_pan_zoom_start(
        mut self,
        callback: impl Fn(PointerPanZoomDetails) + 'static,
    ) -> Self {
        self.callbacks.on_pointer_pan_zoom_start = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn on_pointer_pan_zoom_update(
        mut self,
        callback: impl Fn(PointerPanZoomDetails) + 'static,
    ) -> Self {
        self.callbacks.on_pointer_pan_zoom_update = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn on_pointer_pan_zoom_end(
        mut self,
        callback: impl Fn(PointerPanZoomDetails) + 'static,
    ) -> Self {
        self.callbacks.on_pointer_pan_zoom_end = Some(Rc::new(callback));
        self
    }

    /// Receives aggregate native trackpad gestures without arena arbitration.
    /// Use [`crate::GestureDetector`] when nested gesture ownership matters.
    #[must_use]
    pub fn on_trackpad_gesture(mut self, callback: impl Fn(TrackpadGesture) + 'static) -> Self {
        self.callbacks.on_trackpad_gesture = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn callbacks(mut self, callbacks: ListenerCallbacks) -> Self {
        self.callbacks = callbacks;
        self
    }
}

impl From<Listener> for Widget {
    fn from(value: Listener) -> Self {
        Widget::from_kind(WidgetKind::RawInput {
            kind: Box::new(RawInputKind::Listener {
                callbacks: value.callbacks,
                on_routed_pointer: value.on_routed_pointer,
                behavior: value.behavior,
            }),
            child: value.child,
        })
    }
}

/// Flutter's `MetaData`: attaches `data` to its child for hit testing to
/// report. [`WidgetTree::hit_test_meta_data`](crate::internal::WidgetTree::hit_test_meta_data)
/// returns the data of every `MetaData` under a point, deepest first.
///
/// With [`HitTestBehavior::DeferToChild`], the default, only a hit on the
/// child reports the data; `Opaque` reports it anywhere in its bounds and
/// hides what is behind it; `Translucent` reports it anywhere and lets the
/// widgets behind be hit too.
#[derive(Clone)]
pub struct MetaData {
    data: Rc<dyn Any>,
    behavior: HitTestBehavior,
    child: Option<Widget>,
}

/// The active route this mounted input boundary actually presents.
#[doc(hidden)]
pub struct RouteInputFence(Rc<dyn Fn() -> bool>);

impl RouteInputFence {
    #[must_use]
    pub fn new(is_current: impl Fn() -> bool + 'static) -> Self {
        Self(Rc::new(is_current))
    }

    #[must_use]
    pub fn is_current(&self) -> bool {
        (self.0)()
    }

    /// Keep the checked route fence on the actual pointer hit path.
    #[must_use]
    pub fn wrap(self, child: impl Into<Widget>) -> Widget {
        MetaData::new(self)
            .behavior(HitTestBehavior::Translucent)
            .child(child)
            .into()
    }
}

impl MetaData {
    #[must_use]
    pub fn new(data: impl Any) -> Self {
        Self {
            data: Rc::new(data),
            behavior: HitTestBehavior::DeferToChild,
            child: None,
        }
    }

    #[must_use]
    pub fn behavior(mut self, behavior: HitTestBehavior) -> Self {
        self.behavior = behavior;
        self
    }

    #[must_use]
    pub fn child(mut self, child: impl Into<Widget>) -> Self {
        self.child = Some(child.into());
        self
    }

    /// The data, shared with the hit-test results.
    #[must_use]
    pub fn data(&self) -> &Rc<dyn Any> {
        &self.data
    }
}

impl From<MetaData> for Widget {
    fn from(value: MetaData) -> Self {
        Widget::from_kind(WidgetKind::RawInput {
            kind: Box::new(RawInputKind::MetaData {
                data: value.data,
                behavior: value.behavior,
            }),
            child: value.child,
        })
    }
}

/// Supplies the accessibility gestures of a raw detector independently
/// from its actual pointer recognizers. An empty delegate suppresses all
/// accessibility gestures, but does not affect pointer recognition.
#[derive(Clone, Default)]
pub struct SemanticsGestureDelegate(pub(crate) incular_gestures::GestureCallbacks);

impl SemanticsGestureDelegate {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn on_tap(mut self, callback: impl Fn() + 'static) -> Self {
        self.0.on_tap = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn on_long_press(mut self, callback: impl Fn() + 'static) -> Self {
        self.0.on_long_press = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn on_horizontal_drag_update(
        mut self,
        callback: impl Fn(incular_gestures::DragUpdateDetails) + 'static,
    ) -> Self {
        self.0.on_horizontal_drag_update = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn on_vertical_drag_update(
        mut self,
        callback: impl Fn(incular_gestures::DragUpdateDetails) + 'static,
    ) -> Self {
        self.0.on_vertical_drag_update = Some(Rc::new(callback));
        self
    }
}

impl PartialEq for SemanticsGestureDelegate {
    fn eq(&self, other: &Self) -> bool {
        same_rc(&self.0.on_tap, &other.0.on_tap)
            && same_rc(&self.0.on_long_press, &other.0.on_long_press)
            && same_rc(
                &self.0.on_horizontal_drag_update,
                &other.0.on_horizontal_drag_update,
            )
            && same_rc(
                &self.0.on_vertical_drag_update,
                &other.0.on_vertical_drag_update,
            )
    }
}

/// A gesture detector whose recognizers are created, updated, and disposed
/// by type-erased factories at the retained element boundary.
#[derive(Clone, Default)]
pub struct RawGestureDetector {
    factories: Vec<ErasedGestureRecognizerFactory>,
    semantics: Option<Rc<SemanticsGestureDelegate>>,
    semantic_policy: GestureSemanticPolicy,
    behavior: Option<HitTestBehavior>,
    exclude_from_semantics: bool,
    child: Option<Widget>,
}

impl RawGestureDetector {
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            child: Some(child.into()),
            ..Self::default()
        }
    }

    #[must_use]
    pub fn without_child() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn child(mut self, child: impl Into<Widget>) -> Self {
        self.child = Some(child.into());
        self
    }

    /// Replaces the factory map. A later entry for the same concrete type
    /// replaces its predecessor without changing the original key order.
    #[must_use]
    pub fn gestures<I, F>(mut self, factories: I) -> Self
    where
        I: IntoIterator<Item = F>,
        F: Into<ErasedGestureRecognizerFactory>,
    {
        self.factories.clear();
        for factory in factories {
            self.install_factory(factory.into());
        }
        self
    }

    /// Adds a factory or replaces the one already registered for its type.
    #[must_use]
    pub fn gesture<F>(mut self, factory: F) -> Self
    where
        F: Into<ErasedGestureRecognizerFactory>,
    {
        self.install_factory(factory.into());
        self
    }

    /// Overrides this detector's accessibility gestures without replacing
    /// or simulating any recognizer in its pointer arena.
    #[must_use]
    pub fn semantics(mut self, delegate: SemanticsGestureDelegate) -> Self {
        self.semantics = Some(Rc::new(delegate));
        self
    }

    /// Restricts this detector's accessibility actions, without changing which
    /// gestures it recognises from pointer events. An empty set hides all of
    /// its gesture actions; descendants' independent actions are unaffected.
    ///
    /// By default every detected gesture action is available. Updating this
    /// list on a retained detector applies it at the next semantics frame.
    #[must_use]
    pub fn semantics_actions(
        mut self,
        actions: impl IntoIterator<Item = SemanticActionKind>,
    ) -> Self {
        self.semantic_policy.set_allowed(actions);
        self
    }

    fn install_factory(&mut self, factory: ErasedGestureRecognizerFactory) {
        let kind = factory.type_id();
        if let Some(index) = self
            .factories
            .iter()
            .position(|entry| ErasedGestureRecognizerFactory::type_id(entry) == kind)
        {
            self.factories[index] = factory;
        } else {
            self.factories.push(factory);
        }
    }

    #[must_use]
    pub fn behavior(mut self, behavior: HitTestBehavior) -> Self {
        self.behavior = Some(behavior);
        self
    }

    #[must_use]
    pub fn exclude_from_semantics(mut self, exclude: bool) -> Self {
        self.exclude_from_semantics = exclude;
        self
    }
}

impl From<RawGestureDetector> for Widget {
    fn from(value: RawGestureDetector) -> Self {
        let behavior = value.behavior.unwrap_or(if value.child.is_some() {
            HitTestBehavior::DeferToChild
        } else {
            HitTestBehavior::Translucent
        });
        Widget::from_kind(WidgetKind::RawInput {
            kind: Box::new(RawInputKind::RawGestureDetector {
                factories: value.factories,
                semantics: value.semantics,
                behavior,
                behavior_explicit: value.behavior.is_some(),
                exclude_from_semantics: value.exclude_from_semantics,
            }),
            child: value.child,
        })
        .with_gesture_semantic_policy(value.semantic_policy)
    }
}

/// Read-only diagnostic properties of a mounted raw gesture detector.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawGestureDetectorDiagnostics {
    pub recognizers: Vec<&'static str>,
    pub semantics_override: bool,
    pub exclude_from_semantics: bool,
    pub explicit_behavior: Option<HitTestBehavior>,
}

impl RawGestureDetectorDiagnostics {
    /// Returns the info-level properties in diagnostic display order.
    #[must_use]
    pub fn properties(&self) -> Vec<String> {
        let gestures = if self.recognizers.is_empty() {
            "<none>".to_owned()
        } else {
            self.recognizers.join(", ")
        };
        let mut lines = vec![format!("gestures: {gestures}")];
        if self.exclude_from_semantics {
            lines.push("excludeFromSemantics: true".into());
        } else if self.semantics_override {
            lines.push("semantics: SemanticsGestureDelegate()".into());
        }
        if let Some(behavior) = self.explicit_behavior {
            lines.push(format!("behavior: {}", hit_test_behavior_name(behavior)));
        }
        lines
    }
}

/// Read-only diagnostics for a mouse region's configuration and laid-out box.
#[derive(Clone, Debug, PartialEq)]
pub struct MouseRegionDiagnostics {
    pub parent_offset: Option<incular_core::Offset>,
    pub constraints: Option<incular_config::Constraints>,
    pub size: Option<incular_core::Size>,
    pub behavior: HitTestBehavior,
    pub listeners: Vec<&'static str>,
    pub cursor: MouseCursor,
    pub opaque: bool,
}

impl MouseRegionDiagnostics {
    pub(crate) fn for_region(
        callbacks: &MouseRegionCallbacks,
        purpose: Option<HitTestBehavior>,
        cursor: MouseCursor,
        opaque: bool,
    ) -> Self {
        let listeners = [
            (callbacks.on_enter.is_some(), "enter"),
            (callbacks.on_hover.is_some(), "hover"),
            (callbacks.on_exit.is_some(), "exit"),
        ]
        .into_iter()
        .filter_map(|(set, name)| set.then_some(name))
        .collect();
        Self {
            parent_offset: None,
            constraints: None,
            size: None,
            behavior: purpose.unwrap_or(HitTestBehavior::Opaque),
            listeners,
            cursor,
            opaque,
        }
    }

    /// Info-level properties in Flutter's diagnostic order.
    #[must_use]
    pub fn properties(&self) -> Vec<String> {
        let mut properties = raw_pointer_properties(
            self.parent_offset,
            self.constraints,
            self.size,
            self.behavior,
            &self.listeners,
        )
        .to_vec();
        if let Some(cursor) = mouse_cursor_diagnostic(self.cursor) {
            properties.push(cursor);
        }
        if !self.opaque {
            properties.push("opaque: false".to_owned());
        }
        properties
    }
}

fn mouse_cursor_diagnostic(cursor: MouseCursor) -> Option<String> {
    let name = match cursor {
        MouseCursor::Defer | MouseCursor::Uncontrolled => None,
        MouseCursor::Basic => Some("basic"),
        MouseCursor::Click => Some("click"),
        MouseCursor::Text => Some("text"),
        MouseCursor::Crosshair => Some("precise"),
        MouseCursor::Grab => Some("grab"),
        MouseCursor::Grabbing => Some("grabbing"),
        MouseCursor::NotAllowed => Some("forbidden"),
        MouseCursor::ResizeHorizontal => Some("resizeLeftRight"),
        MouseCursor::ResizeVertical => Some("resizeUpDown"),
        MouseCursor::ResizeUpLeftDownRight => Some("resizeUpLeftDownRight"),
        MouseCursor::ResizeUpRightDownLeft => Some("resizeUpRightDownLeft"),
    };
    name.map(|name| format!("cursor: SystemMouseCursor({name})"))
        .or_else(|| (cursor == MouseCursor::Uncontrolled).then(|| "cursor: uncontrolled".into()))
}

/// Tracks pointer entry, hover, exit, cursor preference, and opaque hit-test
/// behavior for a retained region.
#[derive(Clone)]
pub struct MouseRegion {
    callbacks: MouseRegionCallbacks,
    cursor: MouseCursor,
    opaque: bool,
    behavior: Option<HitTestBehavior>,
    tooltip_exclusive: bool,
    child: Option<Widget>,
}

impl Default for MouseRegion {
    fn default() -> Self {
        Self {
            callbacks: MouseRegionCallbacks::default(),
            cursor: MouseCursor::default(),
            opaque: true,
            behavior: None,
            tooltip_exclusive: false,
            child: None,
        }
    }
}

impl MouseRegion {
    /// Configuration diagnostics before this region enters a render tree.
    #[must_use]
    pub fn render_diagnostics(&self) -> MouseRegionDiagnostics {
        MouseRegionDiagnostics::for_region(&self.callbacks, self.behavior, self.cursor, self.opaque)
    }

    /// Uses the annotation's enter/exit callbacks and cursor without
    /// changing this region's hit-test policy or existing hover callback.
    #[must_use]
    pub fn with_annotation(mut self, annotation: &MouseTrackerAnnotation) -> Self {
        self.callbacks.on_enter = annotation.enter.clone();
        self.callbacks.on_exit = annotation.exit.clone();
        self.cursor = annotation.cursor;
        self
    }

    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            child: Some(child.into()),
            ..Self::default()
        }
    }

    #[must_use]
    pub fn without_child() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn child(mut self, child: impl Into<Widget>) -> Self {
        self.child = Some(child.into());
        self
    }

    #[must_use]
    pub fn on_enter(mut self, callback: impl Fn(RawPointerEvent) + 'static) -> Self {
        self.callbacks.on_enter = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn on_exit(mut self, callback: impl Fn(RawPointerEvent) + 'static) -> Self {
        self.callbacks.on_exit = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn on_hover(mut self, callback: impl Fn(RawPointerEvent) + 'static) -> Self {
        self.callbacks.on_hover = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn cursor(mut self, cursor: MouseCursor) -> Self {
        self.cursor = cursor;
        self
    }

    #[must_use]
    pub fn opaque(mut self, opaque: bool) -> Self {
        self.opaque = opaque;
        self
    }

    #[must_use]
    pub fn hit_test_behavior(mut self, behavior: HitTestBehavior) -> Self {
        self.behavior = Some(behavior);
        self
    }

    #[must_use]
    pub(crate) fn tooltip_exclusive(mut self) -> Self {
        self.tooltip_exclusive = true;
        self
    }

    #[must_use]
    pub fn callbacks(mut self, callbacks: MouseRegionCallbacks) -> Self {
        self.callbacks = callbacks;
        self
    }
}

impl From<MouseRegion> for Widget {
    fn from(value: MouseRegion) -> Self {
        Widget::from_kind(WidgetKind::RawInput {
            kind: Box::new(RawInputKind::MouseRegion {
                callbacks: value.callbacks,
                cursor: value.cursor,
                opaque: value.opaque,
                behavior: value.behavior,
                tooltip_exclusive: value.tooltip_exclusive,
            }),
            child: value.child,
        })
    }
}

/// A group-aware pointer boundary for inside/outside tap callbacks.
#[derive(Clone, Default)]
pub struct TapRegion {
    callbacks: TapRegionCallbacks,
    enabled: bool,
    behavior: HitTestBehavior,
    group_id: Option<TapRegionGroupId>,
    consume_outside_taps: bool,
    child: Option<Widget>,
}

impl TapRegion {
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            child: Some(child.into()),
            enabled: true,
            ..Self::default()
        }
    }

    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    #[must_use]
    pub fn behavior(mut self, behavior: HitTestBehavior) -> Self {
        self.behavior = behavior;
        self
    }

    #[must_use]
    pub fn group_id(mut self, group_id: impl Into<TapRegionGroupId>) -> Self {
        self.group_id = Some(group_id.into());
        self
    }

    #[must_use]
    pub fn clear_group_id(mut self) -> Self {
        self.group_id = None;
        self
    }

    #[must_use]
    pub fn consume_outside_taps(mut self, consume: bool) -> Self {
        self.consume_outside_taps = consume;
        self
    }

    #[must_use]
    pub fn on_tap_inside(mut self, callback: impl Fn(RawPointerEvent) + 'static) -> Self {
        self.callbacks.on_tap_inside = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn on_tap_outside(mut self, callback: impl Fn(RawPointerEvent) + 'static) -> Self {
        self.callbacks.on_tap_outside = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn on_tap_up_inside(mut self, callback: impl Fn(RawPointerEvent) + 'static) -> Self {
        self.callbacks.on_tap_up_inside = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn on_tap_up_outside(mut self, callback: impl Fn(RawPointerEvent) + 'static) -> Self {
        self.callbacks.on_tap_up_outside = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn callbacks(mut self, callbacks: TapRegionCallbacks) -> Self {
        self.callbacks = callbacks;
        self
    }
}

impl From<TapRegion> for Widget {
    fn from(value: TapRegion) -> Self {
        Widget::from_kind(WidgetKind::RawInput {
            kind: Box::new(RawInputKind::TapRegion {
                callbacks: value.callbacks,
                enabled: value.enabled,
                behavior: value.behavior,
                group_id: value.group_id,
                consume_outside_taps: value.consume_outside_taps,
            }),
            child: Some(
                value
                    .child
                    .unwrap_or_else(|| crate::SizedBox::shrink().into()),
            ),
        })
    }
}

/// Establishes the nearest retained tap-region registry for its subtree.
#[derive(Clone)]
pub struct TapRegionSurface {
    child: Widget,
}

impl TapRegionSurface {
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            child: child.into(),
        }
    }
}

impl From<TapRegionSurface> for Widget {
    fn from(value: TapRegionSurface) -> Self {
        Widget::from_kind(WidgetKind::RawInput {
            kind: Box::new(RawInputKind::TapRegionSurface),
            child: Some(value.child),
        })
    }
}

/// A tap region that joins the default text-field group so controls such as
/// increment/decrement buttons do not dismiss the associated editor.
#[derive(Clone, Default)]
pub struct TextFieldTapRegion {
    callbacks: TapRegionCallbacks,
    enabled: bool,
    behavior: HitTestBehavior,
    group_id: TapRegionGroupId,
    consume_outside_taps: bool,
    child: Option<Widget>,
}

impl TextFieldTapRegion {
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            child: Some(child.into()),
            enabled: true,
            group_id: TapRegionGroupId::text_field(),
            ..Self::default()
        }
    }

    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    #[must_use]
    pub fn behavior(mut self, behavior: HitTestBehavior) -> Self {
        self.behavior = behavior;
        self
    }

    #[must_use]
    pub fn group_id(mut self, group_id: impl Into<TapRegionGroupId>) -> Self {
        self.group_id = group_id.into();
        self
    }

    #[must_use]
    pub fn consume_outside_taps(mut self, consume: bool) -> Self {
        self.consume_outside_taps = consume;
        self
    }

    #[must_use]
    pub fn on_tap_inside(mut self, callback: impl Fn(RawPointerEvent) + 'static) -> Self {
        self.callbacks.on_tap_inside = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn on_tap_outside(mut self, callback: impl Fn(RawPointerEvent) + 'static) -> Self {
        self.callbacks.on_tap_outside = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn on_tap_up_inside(mut self, callback: impl Fn(RawPointerEvent) + 'static) -> Self {
        self.callbacks.on_tap_up_inside = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn on_tap_up_outside(mut self, callback: impl Fn(RawPointerEvent) + 'static) -> Self {
        self.callbacks.on_tap_up_outside = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn callbacks(mut self, callbacks: TapRegionCallbacks) -> Self {
        self.callbacks = callbacks;
        self
    }
}

impl From<TextFieldTapRegion> for Widget {
    fn from(value: TextFieldTapRegion) -> Self {
        Widget::from_kind(WidgetKind::RawInput {
            kind: Box::new(RawInputKind::TextFieldTapRegion {
                callbacks: value.callbacks,
                enabled: value.enabled,
                behavior: value.behavior,
                group_id: value.group_id,
                consume_outside_taps: value.consume_outside_taps,
            }),
            child: Some(
                value
                    .child
                    .unwrap_or_else(|| crate::SizedBox::shrink().into()),
            ),
        })
    }
}

/// The listener that made the winning registration, and its callback bound to
/// the event.
pub(crate) type SignalWinner = (Option<crate::tree::ElementId>, Box<dyn FnOnce()>);

/// Flutter `PointerSignalResolver`: lets one handler claim a pointer signal
/// (a wheel or trackpad scroll) that every [`Listener`] on the hit path sees.
///
/// A [`Listener::on_pointer_signal`] callback that wants to act on the event
/// calls [`register`](Self::register) instead of acting right away. Listeners
/// run innermost first, so the innermost registration wins, and scroll views
/// take part as Flutter's `Scrollable` does: a scroll view that would move
/// for the event claims it when it sits inside the registering listener, and
/// loses it to a listener inside it. The winning callback runs once all
/// listeners have seen the event; the other registrations are dropped.
pub struct PointerSignalResolver;

struct SignalClaim {
    listener: Option<crate::tree::ElementId>,
    callback: Box<dyn FnOnce(RawPointerEvent)>,
    event: RawPointerEvent,
}

#[derive(Default)]
struct SignalResolution {
    /// Whether a pointer signal is being dispatched.
    active: bool,
    /// The listener whose callback is running.
    listener: Option<crate::tree::ElementId>,
    claim: Option<SignalClaim>,
}

#[derive(Default)]
struct SignalSessions {
    // Keep the normal, non-nested wheel path allocation-free.
    root: Option<SignalResolution>,
    nested: Vec<SignalResolution>,
}

impl SignalSessions {
    fn push(&mut self, resolution: SignalResolution) {
        if self.root.is_none() {
            self.root = Some(resolution);
        } else {
            self.nested.push(resolution);
        }
    }

    fn current(&mut self) -> Option<&mut SignalResolution> {
        self.nested.last_mut().or(self.root.as_mut())
    }

    fn pop(&mut self) -> SignalResolution {
        self.nested
            .pop()
            .or_else(|| self.root.take())
            .expect("active signal session")
    }
}

thread_local! {
    static SIGNAL_RESOLUTION: std::cell::RefCell<SignalSessions> =
        std::cell::RefCell::new(SignalSessions::default());
}

pub(crate) struct SignalSession {
    open: bool,
}

impl SignalSession {
    fn new(active: bool) -> Self {
        SIGNAL_RESOLUTION.with(|sessions| {
            sessions.borrow_mut().push(SignalResolution {
                active,
                ..SignalResolution::default()
            });
        });
        Self { open: true }
    }

    pub(crate) fn finish(mut self) -> Option<SignalWinner> {
        self.open = false;
        let claim = SIGNAL_RESOLUTION.with(|sessions| sessions.borrow_mut().pop().claim)?;
        let SignalClaim {
            listener,
            callback,
            event,
        } = claim;
        Some((
            listener,
            Box::new(move || {
                // The winning callback no longer dispatches a listener event.
                // Mask an outer session before invoking it, while still allowing
                // the application to start a fresh nested dispatch.
                let _resolved = SignalSession::new(false);
                callback(event);
            }),
        ))
    }
}

impl Drop for SignalSession {
    fn drop(&mut self) {
        if self.open {
            SIGNAL_RESOLUTION.with(|sessions| {
                sessions.borrow_mut().pop();
            });
        }
    }
}

impl PointerSignalResolver {
    /// Registers `callback` to handle `event`. Only the first registration
    /// for the event being dispatched counts; it runs after every listener
    /// has seen the event, unless a scroll view nearer the pointer claims
    /// it. Outside a pointer-signal dispatch the callback runs right away.
    pub fn register(event: &RawPointerEvent, callback: impl FnOnce(RawPointerEvent) + 'static) {
        let event = *event;
        let pending = SIGNAL_RESOLUTION.with(|sessions| {
            let mut sessions = sessions.borrow_mut();
            let Some(resolution) = sessions.current().filter(|resolution| resolution.active) else {
                return Some(callback);
            };
            if resolution.claim.is_none() {
                let listener = resolution.listener;
                resolution.claim = Some(SignalClaim {
                    listener,
                    callback: Box::new(callback),
                    event,
                });
            }
            None
        });
        if let Some(callback) = pending {
            callback(event);
        }
    }

    pub(crate) fn begin() -> SignalSession {
        SignalSession::new(true)
    }

    pub(crate) fn set_listener(listener: Option<crate::tree::ElementId>) {
        SIGNAL_RESOLUTION.with(|sessions| {
            if let Some(resolution) = sessions.borrow_mut().current() {
                resolution.listener = listener;
            }
        });
    }
}

// A registry key selects the phase by its Rust type. The focus and pointer
// are invocation data; they must not change which registered action runs.
macro_rules! editable_outside_intent {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Clone, Default)]
        pub struct $name {
            focus_node: Option<crate::FocusNode>,
            pointer_event: Option<RawPointerEvent>,
        }

        impl $name {
            /// The originating editor's node, for an invocation carrying one.
            #[must_use]
            pub fn focus_node(&self) -> Option<&crate::FocusNode> {
                self.focus_node.as_ref()
            }

            /// The pointer sample that triggered the action.
            #[must_use]
            pub const fn pointer_event(&self) -> Option<RawPointerEvent> {
                self.pointer_event
            }

            pub(crate) fn for_event(focus_node: Option<crate::FocusNode>, event: RawPointerEvent) -> Self {
                Self { focus_node, pointer_event: Some(event) }
            }
        }

        impl PartialEq for $name {
            fn eq(&self, _: &Self) -> bool {
                true
            }
        }

        impl Eq for $name {}

        impl std::hash::Hash for $name {
            fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
                // This type has one action key, independent of its payload.
                state.write_u8(0);
            }
        }
    };
}

editable_outside_intent!(
    /// Handles a press outside a focused editor's tap region.
    /// Register with `Default`; invocation carries its focus node and event.
    EditableTextTapOutsideIntent
);
editable_outside_intent!(
    /// Handles the release of a press outside an editor's tap region.
    /// Register with `Default`; invocation carries the original editor and event.
    EditableTextTapUpOutsideIntent
);

/// The press [`observe_taps`] is following.
#[derive(Default)]
struct ObservedPress(Rc<Cell<Option<RawPointerEvent>>>);

impl crate::tree::RetainedState for ObservedPress {
    fn rebind_revision(&self, _revision: Rc<Cell<u64>>) {}
}

/// Reports taps of the primary button on `child` and leaves them to it.
///
/// A [`crate::GestureDetector`] around a text editor competes for the press
/// and takes it, so the editor gets neither focus nor caret. This one only
/// watches, as the `onTap` of Flutter's `TextField` does: a press that moves
/// away, is held for a long press or gets canceled is no tap.
#[must_use]
pub fn observe_taps(child: impl Into<Widget>, on_tap: Rc<dyn Fn()>) -> Widget {
    use incular_gestures::constants::{LONG_PRESS_TIMEOUT, TOUCH_SLOP};
    let child = child.into();
    Widget::retained_builder(
        |_| ObservedPress::default(),
        move |state, _, _| {
            let (down, up, cancel) = (state.0.clone(), state.0.clone(), state.0.clone());
            let on_tap = on_tap.clone();
            Listener::new(child.clone())
                .on_pointer_down(move |event| {
                    let primary = event
                        .button
                        .is_none_or(|button| button == incular_core::PRIMARY_POINTER_BUTTON);
                    down.set(primary.then_some(event));
                })
                .on_pointer_up(move |event| {
                    let Some(press) = up.take() else { return };
                    let moved = event.position - press.position;
                    if press.pointer == event.pointer
                        && moved.x.hypot(moved.y) <= TOUCH_SLOP
                        && event.time.saturating_duration_since(press.time) < LONG_PRESS_TIMEOUT
                    {
                        on_tap();
                    }
                })
                .on_pointer_cancel(move |_| cancel.set(None))
                .into()
        },
        false,
    )
}
