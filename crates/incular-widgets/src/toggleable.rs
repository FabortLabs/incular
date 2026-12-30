//! Design-neutral interaction and animation for toggle controls.

use std::{cell::Cell, rc::Rc, time::Duration};

use incular_animation::{
    AnimationController, AnimationSource, CurvedAnimation, Curves, TickerProvider,
};
use incular_core::{Color, FloatColor, Offset, Rect, Size, reactivity::DependencySource};
use incular_rendering::{Canvas, RRect};

use crate::{
    Actions, ActivateIntent, CustomPaint, CustomPainter, FocusNode, FocusableActionDetector,
    GestureDetector, MouseCursor, Semantics, Widget, WidgetState, WidgetStates,
    tree::RetainedState,
};

const TOGGLE_DURATION: Duration = Duration::from_millis(200);
const REACTION_FADE_DURATION: Duration = Duration::from_millis(50);
pub const DEFAULT_TOGGLE_REACTION_DURATION: Duration = Duration::from_millis(100);

/// The values available to a custom toggle visual on this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToggleableState {
    pub value: Option<bool>,
    pub states: WidgetStates,
    pub position: f32,
    pub reaction: f32,
    pub hover_fade: f32,
    pub focus_fade: f32,
    pub down_position: Option<Offset>,
    pub reaction_duration: Duration,
}

impl ToggleableState {
    #[must_use]
    pub const fn is_interactive(self) -> bool {
        !self.states.contains(WidgetState::Disabled)
    }
}

type Change = Rc<dyn Fn(Option<bool>)>;

/// A controlled toggle with caller-provided visuals. No color, shape,
/// border, minimum size, or design system is imposed.
#[derive(Clone)]
pub struct Toggleable {
    value: Option<bool>,
    tristate: bool,
    reaction_duration: Duration,
    child: Rc<dyn Fn(ToggleableState) -> Widget>,
    on_changed: Option<Change>,
    focus_node: Option<FocusNode>,
    autofocus: bool,
    mouse_cursor: MouseCursor,
}

impl Toggleable {
    #[must_use]
    pub fn new(value: Option<bool>, child: impl Fn(ToggleableState) -> Widget + 'static) -> Self {
        Self {
            value,
            tristate: false,
            reaction_duration: DEFAULT_TOGGLE_REACTION_DURATION,
            child: Rc::new(child),
            on_changed: None,
            focus_node: None,
            autofocus: false,
            mouse_cursor: MouseCursor::Basic,
        }
    }

    #[must_use]
    pub fn with_child(value: Option<bool>, child: impl Into<Widget>) -> Self {
        let child = child.into();
        Self::new(value, move |_| child.clone())
    }

    /// Builds a control with a paint delegate, without adding visual defaults.
    #[must_use]
    pub fn painted<P: ToggleablePainter + 'static>(
        value: Option<bool>,
        size: Size,
        painter: impl Fn(ToggleableState) -> P + 'static,
    ) -> Self {
        Self::new(value, move |state| {
            CustomPaint::from_painter(size, painter(state)).into()
        })
    }

    #[must_use]
    pub fn tristate(mut self, enabled: bool) -> Self {
        self.tristate = enabled;
        self
    }

    #[must_use]
    pub fn reaction_animation_duration(mut self, duration: Duration) -> Self {
        self.reaction_duration = duration;
        self
    }

    #[must_use]
    pub fn on_changed(mut self, on_changed: impl Fn(Option<bool>) + 'static) -> Self {
        self.on_changed = Some(Rc::new(on_changed));
        self
    }

    #[must_use]
    pub fn focus_node(mut self, node: FocusNode) -> Self {
        self.focus_node = Some(node);
        self
    }

    #[must_use]
    pub fn autofocus(mut self, autofocus: bool) -> Self {
        self.autofocus = autofocus;
        self
    }

    #[must_use]
    pub fn mouse_cursor(mut self, cursor: MouseCursor) -> Self {
        self.mouse_cursor = cursor;
        self
    }

    fn next_value(&self) -> Option<bool> {
        match self.value {
            Some(false) => Some(true),
            Some(true) if self.tristate => None,
            Some(true) | None => Some(false),
        }
    }
}

struct Mount {
    ticker: TickerProvider,
    value: Cell<Option<bool>>,
    focus_node: FocusNode,
    position: AnimationController,
    position_curve: CurvedAnimation,
    reaction: AnimationController,
    hover_fade: AnimationController,
    focus_fade: AnimationController,
    hovering: Cell<bool>,
    focused: Cell<bool>,
    down_position: Cell<Option<Offset>>,
    changed: DependencySource,
}

impl Mount {
    fn new(value: Option<bool>, duration: Duration) -> Self {
        let ticker = TickerProvider::multiple("Toggleable");
        let controller = |duration| {
            AnimationController::new(duration)
                .with_vsync_provider(&ticker)
                .expect("the Toggleable owns four tickers")
        };
        let position =
            controller(TOGGLE_DURATION).with_value(if value == Some(false) { 0. } else { 1. });
        let position_curve =
            CurvedAnimation::new(position.clone(), Curves::EASE_IN).reverse_curve(Curves::EASE_OUT);
        Self {
            value: Cell::new(value),
            focus_node: FocusNode::new(),
            position,
            position_curve,
            reaction: controller(duration),
            hover_fade: controller(REACTION_FADE_DURATION),
            focus_fade: controller(REACTION_FADE_DURATION),
            hovering: Cell::new(false),
            focused: Cell::new(false),
            down_position: Cell::new(None),
            changed: DependencySource::default(),
            ticker,
        }
    }

    fn update_value(&self, value: Option<bool>) {
        if self.value.replace(value) != value {
            if value.is_none() {
                self.position.set_value(0.);
            }
            Self::drive(&self.position, value != Some(false));
        }
    }

    fn drive(controller: &AnimationController, active: bool) {
        if active {
            controller.forward_on_next_tick();
        } else {
            controller.reverse_on_next_tick();
        }
    }

    fn press(&self, point: Option<Offset>) {
        if self.down_position.replace(point) != point {
            self.changed.notify();
        }
        Self::drive(&self.reaction, point.is_some());
    }

    fn highlight(&self, active: bool, focus: bool) {
        let (flag, animation) = if focus {
            (&self.focused, &self.focus_fade)
        } else {
            (&self.hovering, &self.hover_fade)
        };
        if flag.replace(active) != active {
            self.changed.notify();
            Self::drive(animation, active);
        }
    }

    fn state(&self, enabled: bool) -> ToggleableState {
        let _ = self.changed.track();
        let value = self.value.get();
        let mut states = WidgetStates::new();
        for (present, state) in [
            (!enabled, WidgetState::Disabled),
            (self.hovering.get(), WidgetState::Hovered),
            (self.focused.get(), WidgetState::Focused),
            (value != Some(false), WidgetState::Selected),
        ] {
            if present {
                states = states.with(state);
            }
        }
        ToggleableState {
            value,
            states,
            position: self.position_curve.value(),
            reaction: Curves::FAST_OUT_SLOW_IN.transform(self.reaction.value()),
            hover_fade: Curves::FAST_OUT_SLOW_IN.transform(self.hover_fade.value()),
            focus_fade: Curves::FAST_OUT_SLOW_IN.transform(self.focus_fade.value()),
            down_position: enabled.then(|| self.down_position.get()).flatten(),
            reaction_duration: self.reaction.duration(),
        }
    }
}

impl RetainedState for Mount {
    fn rebind_revision(&self, _: Rc<Cell<u64>>) {}
}

impl Drop for Mount {
    fn drop(&mut self) {
        self.position_curve.dispose();
        self.position.dispose();
        self.reaction.dispose();
        self.hover_fade.dispose();
        self.focus_fade.dispose();
        self.ticker
            .dispose()
            .expect("all four Toggleable tickers were disposed");
        self.focus_node.dispose();
    }
}

impl From<Toggleable> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(config: Toggleable) -> Self {
        debug_assert!(config.tristate || config.value.is_some());
        let value = config.value;
        let duration = config.reaction_duration;
        Widget::mount_scoped_builder(
            move |_| Mount::new(value, duration),
            move |mount, context| {
                crate::TickerMode::apply_to_provider(context, &mount.ticker);
                mount.update_value(config.value);
                let enabled = config.on_changed.is_some();
                let state = mount.state(enabled);
                let semantic = Semantics::new((config.child)(state)).enabled(enabled);
                let mut detector = GestureDetector::new(semantic).exclude_from_semantics(!enabled);
                let mut actions = Actions::<ActivateIntent>::typed();
                if let Some(change) = &config.on_changed {
                    let next = config.next_value();
                    let activate = {
                        let change = change.clone();
                        move || change(next)
                    };
                    actions.register(ActivateIntent, activate.clone());
                    detector = detector
                        .on_tap_down({
                            let mount = Rc::downgrade(mount);
                            move |event| {
                                if let Some(mount) = mount.upgrade() {
                                    mount.press(Some(event.local_position));
                                }
                            }
                        })
                        .on_tap(activate)
                        .on_tap_up({
                            let mount = Rc::downgrade(mount);
                            move |_| {
                                if let Some(mount) = mount.upgrade() {
                                    mount.press(None);
                                }
                            }
                        })
                        .on_tap_cancel({
                            let mount = Rc::downgrade(mount);
                            move || {
                                if let Some(mount) = mount.upgrade() {
                                    mount.press(None);
                                }
                            }
                        });
                }
                FocusableActionDetector::new(detector)
                    .focus_node(
                        config
                            .focus_node
                            .as_ref()
                            .unwrap_or(&mount.focus_node)
                            .clone(),
                    )
                    .autofocus(config.autofocus)
                    .enabled(enabled)
                    .mouse_cursor(config.mouse_cursor)
                    .actions(Rc::new(actions))
                    .on_show_focus_highlight({
                        let mount = Rc::downgrade(mount);
                        move |active| {
                            if let Some(mount) = mount.upgrade() {
                                mount.highlight(active, true);
                            }
                        }
                    })
                    .on_show_hover_highlight({
                        let mount = Rc::downgrade(mount);
                        move |active| {
                            if let Some(mount) = mount.upgrade() {
                                mount.highlight(active, false);
                            }
                        }
                    })
                    .into()
            },
        )
    }
}

/// A custom painter used for a toggle's design-neutral visual.
pub trait ToggleablePainter: CustomPainter {
    /// Draws the optional radial reaction with Flutter's nested color blending.
    fn paint_radial_reaction(
        canvas: &mut Canvas,
        origin: Offset,
        state: ToggleableState,
        style: ToggleableRadialReaction,
    ) {
        let held_highlight = state.states.contains(WidgetState::Focused)
            || state.states.contains(WidgetState::Hovered);
        let radius = if held_highlight {
            style.radius
        } else {
            style.radius * state.reaction
        };
        if !radius.is_finite()
            || radius <= 0.
            || (state.reaction == 0. && state.focus_fade == 0. && state.hover_fade == 0.)
        {
            return;
        }
        let blend = |a, b, fraction| {
            FloatColor::lerp(Some(a), Some(b), f64::from(fraction))
                .expect("both color endpoints are present")
        };
        let color = blend(style.inactive.into(), style.active.into(), state.position);
        let color = blend(color, style.hover.into(), state.hover_fade);
        let color = blend(color, style.focus.into(), state.focus_fade).to_srgba8();
        let bounds = Rect::from_origin_size(
            origin - Offset::new(radius, radius),
            Size::new(radius * 2., radius * 2.),
        );
        canvas.rrect(RRect::uniform(bounds, radius), color);
    }
}

/// Optional color and radius inputs for a custom painter's radial reaction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToggleableRadialReaction {
    pub radius: f32,
    pub inactive: Color,
    pub active: Color,
    pub hover: Color,
    pub focus: Color,
}
