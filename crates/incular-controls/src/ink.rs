//! Flutter's interactive ink features: `InkRipple` (the Material 3 default
//! off Android), `InkSplash` (the Material 2 default) and `InkHighlight`.
//!
//! Each splash runs on its own vsync animation controllers with Flutter's
//! durations, curves and integer alpha tweens, and is clipped to the shape
//! of its surface. A splash is removed once it has faded out.
//!
//! [`inked`] is the `InkWell` that design systems put under their own
//! callbacks and semantics.

use std::{
    cell::{Cell, OnceCell, RefCell},
    rc::{Rc, Weak},
    time::Duration,
};

use incular_config::Clip;
use incular_core::{Color, Lerp, Offset, Size};
use incular_widgets::internal::{
    ActionInkEvent, ActionInteractionController, ActionInteractionState, ActionSurface,
};
use incular_widgets::{
    AnimationController, AnimationStatus, BorderRadius, BoxDecoration, Center, ClipRRect,
    Container, Curve, IgnorePointer, OverflowBox, Positioned, SizedBox, Stack, StackFit, Widget,
};

use crate::styles::SplashFactory;

// `ink_ripple.dart`.
const UNCONFIRMED_RIPPLE: Duration = Duration::from_secs(1);
const RIPPLE_FADE_IN: Duration = Duration::from_millis(75);
const RIPPLE_RADIUS: Duration = Duration::from_millis(225);
const RIPPLE_FADE_OUT: Duration = Duration::from_millis(375);
const RIPPLE_CANCEL: Duration = Duration::from_millis(75);
const RIPPLE_FADE_OUT_INTERVAL_START: f32 = 225.0 / 375.0;

// `ink_splash.dart`.
const UNCONFIRMED_SPLASH: Duration = Duration::from_secs(1);
const SPLASH_FADE: Duration = Duration::from_millis(200);
/// Logical pixels per millisecond.
const SPLASH_CONFIRMED_VELOCITY: f32 = 1.0;

/// Flutter `IntTween.lerp`: `(begin + (end - begin) * t).round()`.
fn int_tween(begin: u8, end: u8, t: f32) -> u8 {
    let (begin, end) = (f32::from(begin), f32::from(end));
    (begin + (end - begin) * t).round().clamp(0.0, 255.0) as u8
}

fn vsync(duration: Duration) -> AnimationController {
    AnimationController::new(duration).with_vsync()
}

enum Kind {
    Ripple {
        fade_in: AnimationController,
        radius: AnimationController,
        fade_out: AnimationController,
    },
    Splash {
        radius: AnimationController,
        alpha: AnimationController,
    },
}

struct Splash {
    position: Offset,
    size: Size,
    color: Color,
    target_radius: f32,
    kind: Kind,
    done: Rc<Cell<bool>>,
}

impl Splash {
    fn new(factory: SplashFactory, position: Offset, size: Size, color: Color) -> Option<Self> {
        let done = Rc::new(Cell::new(false));
        let (kind, target_radius) = match factory {
            SplashFactory::NoSplash => return None,
            // `InkSparkle` is a fragment shader on Android only; elsewhere
            // Material 3 uses `InkRipple`.
            SplashFactory::Ripple | SplashFactory::Sparkle => {
                // `_getTargetRadius`: half the diagonal.
                let target = size.width.hypot(size.height) / 2.0;
                let fade_in = vsync(RIPPLE_FADE_IN);
                fade_in.forward_on_next_tick();
                let radius = vsync(UNCONFIRMED_RIPPLE);
                radius.forward_on_next_tick();
                let fade_out = vsync(RIPPLE_FADE_OUT);
                (
                    Kind::Ripple {
                        fade_in,
                        radius,
                        fade_out,
                    },
                    target,
                )
            }
            SplashFactory::Splash => {
                // `_getSplashRadiusForPositionInSize`: the farthest corner.
                let corners = [
                    Offset::ZERO,
                    Offset::new(size.width, 0.0),
                    Offset::new(0.0, size.height),
                    Offset::new(size.width, size.height),
                ];
                let target = corners
                    .iter()
                    .map(|corner| (position.x - corner.x).hypot(position.y - corner.y))
                    .fold(0.0_f32, f32::max)
                    .ceil();
                let radius = vsync(UNCONFIRMED_SPLASH);
                radius.forward_on_next_tick();
                let alpha = vsync(SPLASH_FADE);
                (Kind::Splash { radius, alpha }, target)
            }
        };
        // The splash is disposed once its fade completes.
        let fade = match &kind {
            Kind::Ripple { fade_out, .. } => fade_out,
            Kind::Splash { alpha, .. } => alpha,
        };
        let flag = Rc::downgrade(&done);
        fade.add_status_listener(move |status| {
            if status == AnimationStatus::Completed
                && let Some(flag) = flag.upgrade()
            {
                flag.set(true);
            }
        });
        Some(Self {
            position,
            size,
            color,
            target_radius,
            kind,
            done,
        })
    }

    fn controllers(&self) -> Vec<&AnimationController> {
        match &self.kind {
            Kind::Ripple {
                fade_in,
                radius,
                fade_out,
            } => vec![fade_in, radius, fade_out],
            Kind::Splash { radius, alpha } => vec![radius, alpha],
        }
    }

    fn confirm(&self) {
        match &self.kind {
            Kind::Ripple {
                fade_in,
                radius,
                fade_out,
            } => {
                radius.set_duration(RIPPLE_RADIUS);
                radius.forward_on_next_tick();
                fade_in.forward_on_next_tick();
                fade_out.animate_to_on_next_tick_curved(1.0, Some(RIPPLE_FADE_OUT), Curve::Linear);
            }
            Kind::Splash { radius, alpha } => {
                let millis = (self.target_radius / SPLASH_CONFIRMED_VELOCITY).floor();
                radius.set_duration(Duration::from_millis(millis.max(0.0) as u64));
                radius.forward_on_next_tick();
                alpha.forward_on_next_tick();
            }
        }
    }

    fn cancel(&self) {
        match &self.kind {
            Kind::Ripple {
                fade_in, fade_out, ..
            } => {
                fade_in.stop();
                let value = 1.0 - fade_in.value();
                fade_out.set_value(value);
                if value < 1.0 {
                    fade_out.animate_to_on_next_tick_curved(
                        1.0,
                        Some(RIPPLE_CANCEL),
                        Curve::Linear,
                    );
                } else {
                    self.done.set(true);
                }
            }
            Kind::Splash { alpha, .. } => {
                alpha.forward_on_next_tick();
            }
        }
    }

    /// The circle to paint: center, radius and color (`paintFeature`).
    fn circle(&self) -> (Offset, f32, Color) {
        let alpha = self.color.alpha;
        match &self.kind {
            Kind::Ripple {
                fade_in,
                radius,
                fade_out,
            } => {
                let painted = if fade_in.is_animating() {
                    int_tween(0, alpha, fade_in.value())
                } else {
                    let t = Curve::interval(RIPPLE_FADE_OUT_INTERVAL_START, 1.0, &Curve::Linear)
                        .apply(fade_out.value());
                    int_tween(alpha, 0, t)
                };
                let eased = Curve::Ease.apply(radius.value());
                let center = self.position.lerp(
                    &Offset::new(self.size.width / 2.0, self.size.height / 2.0),
                    eased,
                );
                let r = self.target_radius * 0.30
                    + (self.target_radius + 5.0 - self.target_radius * 0.30) * eased;
                (
                    center,
                    r,
                    Color::rgba(self.color.red, self.color.green, self.color.blue, painted),
                )
            }
            Kind::Splash {
                radius,
                alpha: fade,
            } => {
                let painted = int_tween(alpha, 0, fade.value());
                (
                    self.position,
                    self.target_radius * radius.value(),
                    Color::rgba(self.color.red, self.color.green, self.color.blue, painted),
                )
            }
        }
    }
}

/// The splashes of one surface: Flutter's `InkWell._splashes` and
/// `_currentSplash`.
struct InkSplashes {
    splashes: RefCell<Vec<Splash>>,
    /// The splash of the press in progress, by index into `splashes`.
    current: Cell<Option<usize>>,
    revision: Weak<Cell<u64>>,
}

impl InkSplashes {
    fn new(revision: &Rc<Cell<u64>>) -> Self {
        Self {
            splashes: RefCell::new(Vec::new()),
            current: Cell::new(None),
            revision: Rc::downgrade(revision),
        }
    }

    /// Applies the press events since the last build. `color` is the
    /// overlay resolved for the pressed state.
    fn handle(&self, events: Vec<ActionInkEvent>, factory: SplashFactory, color: Color) {
        for event in events {
            match event {
                ActionInkEvent::Down { position, size } => {
                    // `_startNewSplash`: the previous current splash cancels.
                    self.cancel_current();
                    if let Some(splash) = Splash::new(factory, position, size, color) {
                        for controller in splash.controllers() {
                            let revision = self.revision.clone();
                            controller.add_listener(move |_| {
                                if let Some(revision) = revision.upgrade() {
                                    revision.set(revision.get().wrapping_add(1));
                                }
                            });
                        }
                        let mut splashes = self.splashes.borrow_mut();
                        splashes.push(splash);
                        self.current.set(Some(splashes.len() - 1));
                    }
                }
                ActionInkEvent::Confirm => {
                    if let Some(index) = self.current.take()
                        && let Some(splash) = self.splashes.borrow().get(index)
                    {
                        splash.confirm();
                    }
                }
                ActionInkEvent::Cancel => self.cancel_current(),
            }
        }
    }

    fn cancel_current(&self) {
        if let Some(index) = self.current.take()
            && let Some(splash) = self.splashes.borrow().get(index)
        {
            splash.cancel();
        }
    }

    /// The splash layer, clipped to the button's shape, or `None` while no
    /// splash shows. Without a shape it is not clipped. Faded splashes are
    /// dropped here.
    fn layer(&self, shape: Option<BorderRadius>) -> Option<Widget> {
        {
            let mut splashes = self.splashes.borrow_mut();
            if splashes.iter().any(|splash| splash.done.get()) {
                let current = self.current.get();
                let mut kept = 0;
                let mut remapped = None;
                let old = std::mem::take(&mut *splashes);
                for (index, splash) in old.into_iter().enumerate() {
                    if splash.done.get() {
                        continue;
                    }
                    if current == Some(index) {
                        remapped = Some(kept);
                    }
                    splashes.push(splash);
                    kept += 1;
                }
                self.current.set(remapped);
            }
        }
        let splashes = self.splashes.borrow();
        if splashes.is_empty() {
            return None;
        }
        let circles = splashes.iter().map(|splash| {
            let (center, r, color) = splash.circle();
            let r = r.max(0.0);
            Widget::from(
                Positioned::new(
                    Container::new().decoration(
                        BoxDecoration::new()
                            .color(color)
                            .border_radius(BorderRadius::circular(r)),
                    ),
                )
                .left(center.x - r)
                .top(center.y - r)
                .width(r * 2.0)
                .height(r * 2.0),
            )
        });
        let sized: Widget = SizedBox::expand().into();
        let stack = Stack::new(std::iter::once(sized).chain(circles));
        Some(match shape {
            Some(radius) => IgnorePointer::new(ClipRRect::new(radius, stack)).into(),
            None => IgnorePointer::new(stack.clip_behavior(Clip::None)).into(),
        })
    }
}

/// Where the ink of a surface shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum InkShape {
    /// Over the whole surface, within these corners: an `InkWell`.
    Contained(BorderRadius),
    /// The highlight is a circle of this radius around the middle, and the
    /// splash may leave the surface: an `InkResponse`.
    Circle(f32),
}

/// What Flutter's `InkResponse` paints with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InkStyle {
    pub hover: Color,
    pub focus: Color,
    pub highlight: Color,
    pub splash: Color,
    pub splash_factory: SplashFactory,
    pub shape: InkShape,
}

/// `getFadeDurationForType`, in the order of [`Ink::highlights`].
const HIGHLIGHT_FADES: [Duration; 3] = [
    Duration::from_millis(50),
    Duration::from_millis(50),
    Duration::from_millis(200),
];

/// The ink of one mounted surface. A surface that never was hovered, focused
/// or pressed has no more than this.
pub struct Ink {
    interaction: ActionInteractionController,
    splashes: InkSplashes,
    /// Hover, focus and press: the `InkHighlight`s of `_highlights`.
    highlights: [OnceCell<AnimationController>; 3],
}

impl Ink {
    #[must_use]
    pub fn new() -> Rc<Self> {
        let interaction = ActionInteractionController::new();
        Rc::new(Self {
            splashes: InkSplashes::new(&interaction.revision()),
            interaction,
            highlights: Default::default(),
        })
    }

    pub(crate) const fn interaction(&self) -> &ActionInteractionController {
        &self.interaction
    }

    /// Fades a highlight towards `shown`, and returns its color now.
    fn highlight(&self, index: usize, shown: bool, color: Color) -> Option<Color> {
        let slot = &self.highlights[index];
        if slot.get().is_none() && !shown {
            return None;
        }
        let fade = slot.get_or_init(|| {
            let fade = vsync(HIGHLIGHT_FADES[index]);
            let revision = Rc::downgrade(&self.interaction.revision());
            fade.add_listener(move |_| {
                if let Some(revision) = revision.upgrade() {
                    revision.set(revision.get().wrapping_add(1));
                }
            });
            fade
        });
        let showing = matches!(
            fade.status(),
            AnimationStatus::Forward | AnimationStatus::Completed
        );
        if shown && !showing {
            fade.forward_on_next_tick();
        } else if !shown && showing {
            fade.reverse_on_next_tick();
        }
        let alpha = int_tween(0, color.alpha, fade.value());
        (alpha != 0).then_some(Color { alpha, ..color })
    }

    /// What shows now, from the bottom up. Each layer fills the surface.
    pub(crate) fn layers(&self, style: &InkStyle, active: bool) -> Vec<Widget> {
        let state = if active {
            self.interaction.state()
        } else {
            ActionInteractionState::default()
        };
        let events = self.interaction.take_ink_events();
        if active && !events.is_empty() {
            self.splashes
                .handle(events, style.splash_factory, style.splash);
        }
        let hover = self.highlight(0, state.hovered, style.hover);
        let focus = self.highlight(1, state.focused, style.focus);
        let press = self.highlight(2, state.pressed, style.highlight);
        let contained = match style.shape {
            InkShape::Contained(radius) => Some(radius),
            InkShape::Circle(_) => None,
        };
        // In the order Flutter adds the features: a press starts its splash
        // before its highlight.
        let under = [hover, focus].into_iter().flatten();
        under
            .map(|color| highlight_box(color, style.shape))
            .chain(self.splashes.layer(contained))
            .chain(press.map(|color| highlight_box(color, style.shape)))
            .map(|layer| Positioned::fill(layer).into())
            .collect()
    }

    /// The ink on what is behind `content`, and under `content`. It covers the
    /// box of `content`, which need not be all of the surface.
    #[must_use]
    pub fn under(self: &Rc<Self>, style: InkStyle, active: bool, content: Widget) -> Widget {
        let ink = Rc::clone(self);
        // A key keeps the element when layers appear before it.
        let content = match content.key() {
            Some(_) => content,
            None => content.with_key(CONTENT_KEY),
        };
        Widget::stateful_builder(self.interaction.revision(), move |context| {
            ink.interaction.set_ink_box(context);
            let mut children = ink.layers(&style, active);
            children.push(content.clone());
            Stack::new(children).fit(StackFit::Passthrough).into()
        })
    }
}

/// The key of a surface's content in its ink stack.
pub(crate) const CONTENT_KEY: u64 = 0;

fn highlight_box(color: Color, shape: InkShape) -> Widget {
    let fill = |radius| {
        let decoration = BoxDecoration::new().color(color).border_radius(radius);
        Container::new().decoration(decoration)
    };
    match shape {
        InkShape::Contained(radius) => fill(radius).into(),
        InkShape::Circle(radius) => {
            let size = radius * 2.0;
            let circle = fill(BorderRadius::circular(radius))
                .width(size)
                .height(size);
            let free = OverflowBox::new(circle)
                .min_width(0.0)
                .min_height(0.0)
                .max_width(size)
                .max_height(size);
            IgnorePointer::new(Center::new(free)).into()
        }
    }
}

/// Flutter's `InkResponse` without its look: a surface to press whose ink
/// outlives rebuilds, so a tap that rebuilds the page still ends its ripple.
/// `content` places the ink with [`Ink::under`]; `surface` adds the callbacks.
#[must_use]
pub fn inked(
    content: impl Fn(&Rc<Ink>) -> Widget + 'static,
    surface: impl Fn(ActionSurface) -> ActionSurface + 'static,
) -> Widget {
    Widget::with_mounted_value(Ink::new, move |ink, _| {
        let bare = ActionSurface::with_child(content(ink))
            .hover_color(Color::TRANSPARENT)
            .pressed_color(Color::TRANSPARENT)
            .focused_color(Color::TRANSPARENT)
            .disabled_color(Color::TRANSPARENT)
            .interaction_controller(ink.interaction.clone());
        surface(bare).into()
    })
}
