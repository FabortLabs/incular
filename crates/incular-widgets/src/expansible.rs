//! Design-neutral Expansible and its shared mutation controller.

use std::{cell::Cell, fmt, rc::Rc, time::Duration};

use incular_animation::{
    AnimationController, AnimationSource, AnimationStatus, AnimationStyle, Curve, CurvedAnimation,
    DoubleAnimation, scheduler::current_frame_time,
};
use incular_config::{Alignment, MainAxisSize};
use incular_core::{ChangeNotifier, ChangeNotifierSubscription, reactivity::DependencySource};
use typed_builder::TypedBuilder;

use crate::{
    Align, AnimatedBuilder, BuildContext, ClipRect, Column, Offstage, PageStorage, PageStorageKey,
    SizedBox, TickerMode, Widget, tree::RetainedState,
};

#[derive(Default)]
struct ControllerState {
    expanded: Cell<bool>,
    disposed: Cell<bool>,
    changes: ChangeNotifier,
}

/// Shared state for a design-neutral Expansible.
#[derive(Clone, Default)]
pub struct ExpansibleController(Rc<ControllerState>);

impl fmt::Debug for ExpansibleController {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ExpansibleController")
            .field("expanded", &self.0.expanded.get())
            .finish()
    }
}

impl PartialEq for ExpansibleController {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone)]
struct ExpansionScope(ExpansibleController);

impl ExpansibleController {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn is_expanded(&self) -> bool {
        if !self.0.disposed.get() {
            self.0.changes.track();
        }
        self.0.expanded.get()
    }

    pub fn expand(&self) {
        self.set_expanded(true);
    }

    pub fn collapse(&self) {
        self.set_expanded(false);
    }

    pub fn toggle(&self) {
        self.set_expanded(!self.0.expanded.get());
    }

    fn set_expanded(&self, expanded: bool) {
        if self.0.expanded.replace(expanded) != expanded {
            self.0.changes.notify_listeners();
        }
    }

    /// Listens for actual changes until the subscription is dropped.
    pub fn add_listener(&self, listener: impl Fn() + 'static) -> ChangeNotifierSubscription {
        self.0.changes.add_listener(listener)
    }

    /// Releases callbacks owned by this shared controller.
    pub fn dispose(&self) {
        self.0.changes.dispose();
        self.0.disposed.set(true);
    }

    /// Finds the nearest enclosing expansible without subscribing.
    #[must_use]
    pub fn maybe_of(context: &BuildContext<'_>) -> Option<Self> {
        context.find::<ExpansionScope>().map(|scope| scope.0)
    }

    /// Finds the nearest enclosing expansible. Panics if there is none.
    #[track_caller]
    #[must_use]
    pub fn of(context: &BuildContext<'_>) -> Self {
        Self::maybe_of(context).expect(
            "ExpansibleController::of needs an Expansible ancestor. Use a Builder below the Expansible.",
        )
    }
}

impl crate::Listenable for ExpansibleController {
    fn track(&self) {
        let _ = self.is_expanded();
    }
}

type PartCallback = dyn for<'a> Fn(&BuildContext<'a>, DoubleAnimation) -> Widget;
type ComposeCallback = dyn for<'a> Fn(&BuildContext<'a>, Widget, Widget, DoubleAnimation) -> Widget;

struct Callback<F: ?Sized>(Rc<F>);

impl<F: ?Sized> Clone for Callback<F> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<F: ?Sized> PartialEq for Callback<F> {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl<F: ?Sized> fmt::Debug for Callback<F> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ExpansibleCallback").finish_non_exhaustive()
    }
}

/// An expandable container with an always-visible header and a clipped
/// animated body. It imposes no tap target, colors, icons, or borders.
#[derive(Clone, Debug, PartialEq, TypedBuilder)]
pub struct Expansible {
    #[builder(default = false)]
    expanded: bool,
    #[builder(setter(into))]
    header: Widget,
    #[builder(setter(into))]
    body: Widget,
    #[builder(default = Duration::from_millis(200))]
    duration: Duration,
    #[builder(default = Curve::Ease)]
    curve: Curve,
    #[builder(default, setter(strip_option))]
    reverse_curve: Option<Curve>,
    #[builder(default = true)]
    maintain_state: bool,
    #[builder(default, setter(strip_option))]
    controller: Option<ExpansibleController>,
    #[builder(default, setter(strip_option))]
    animation_style: Option<AnimationStyle>,
    #[builder(default, setter(strip_option))]
    page_storage_key: Option<PageStorageKey>,
    #[builder(default, setter(skip))]
    header_builder: Option<Callback<PartCallback>>,
    #[builder(default, setter(skip))]
    body_builder: Option<Callback<PartCallback>>,
    #[builder(default, setter(skip))]
    compose: Option<Callback<ComposeCallback>>,
}

impl Expansible {
    #[must_use]
    pub fn new(header: impl Into<Widget>, body: impl Into<Widget>) -> Self {
        Self::builder().header(header).body(body).build()
    }

    /// Sets the state when no external controller is supplied.
    #[must_use]
    pub fn expanded(mut self, expanded: bool) -> Self {
        self.expanded = expanded;
        self
    }

    #[must_use]
    pub fn controller(mut self, controller: ExpansibleController) -> Self {
        self.controller = Some(controller);
        self
    }

    /// Sets the fallback animation duration. Defaults to 200 ms.
    #[must_use]
    pub fn duration(mut self, duration: Duration) -> Self {
        self.duration = duration;
        self
    }

    /// Sets the fallback opening curve. Defaults to ease.
    #[must_use]
    pub fn curve(mut self, curve: Curve) -> Self {
        self.curve = curve;
        self
    }

    #[must_use]
    pub fn reverse_curve(mut self, curve: Curve) -> Self {
        self.reverse_curve = Some(curve);
        self
    }

    /// Overrides the provided duration and curve properties.
    #[must_use]
    pub fn animation_style(mut self, style: AnimationStyle) -> Self {
        self.animation_style = Some(style);
        self
    }

    /// Keeps the body mounted and mutes its tickers while fully closed.
    /// Enabled by default.
    #[must_use]
    pub fn maintain_state(mut self, maintain: bool) -> Self {
        self.maintain_state = maintain;
        self
    }

    /// Uses the nearest PageStorage bucket to restore expansion state.
    #[must_use]
    pub fn page_storage_key(mut self, key: impl Into<PageStorageKey>) -> Self {
        self.page_storage_key = Some(key.into());
        self
    }

    /// Builds both components with the raw expansion animation.
    #[must_use]
    pub fn with_builders<H: Into<Widget>, B: Into<Widget>>(
        header: impl for<'a> Fn(&BuildContext<'a>, DoubleAnimation) -> H + 'static,
        body: impl for<'a> Fn(&BuildContext<'a>, DoubleAnimation) -> B + 'static,
    ) -> Self {
        Self::new(SizedBox::shrink(), SizedBox::shrink())
            .header_builder(header)
            .body_builder(body)
    }

    #[must_use]
    pub fn header_builder<W: Into<Widget>>(
        mut self,
        builder: impl for<'a> Fn(&BuildContext<'a>, DoubleAnimation) -> W + 'static,
    ) -> Self {
        self.header_builder = Some(Callback(Rc::new(move |ctx, animation| {
            builder(ctx, animation).into()
        })));
        self
    }

    #[must_use]
    pub fn body_builder<W: Into<Widget>>(
        mut self,
        builder: impl for<'a> Fn(&BuildContext<'a>, DoubleAnimation) -> W + 'static,
    ) -> Self {
        self.body_builder = Some(Callback(Rc::new(move |ctx, animation| {
            builder(ctx, animation).into()
        })));
        self
    }

    /// Composes the header and the clipped animated body. The default
    /// places them in a minimum-height column.
    #[must_use]
    pub fn expansible_builder<W: Into<Widget>>(
        mut self,
        builder: impl for<'a> Fn(&BuildContext<'a>, Widget, Widget, DoubleAnimation) -> W + 'static,
    ) -> Self {
        self.compose = Some(Callback(Rc::new(move |ctx, header, body, animation| {
            builder(ctx, header, body, animation).into()
        })));
        self
    }
}

struct ExpansionState {
    clock: AnimationController,
    height: Rc<CurvedAnimation>,
    fallback: ExpansibleController,
    configured_expanded: Cell<Option<bool>>,
    target: Cell<Option<bool>>,
    closed: Rc<Cell<bool>>,
    reached_end: DependencySource,
}

impl RetainedState for ExpansionState {
    const DISPOSE_ON_UNMOUNT: bool = true;

    // The controller and terminal animation status use tracked dependencies.
    fn rebind_revision(&self, _: Rc<Cell<u64>>) {}

    fn dispose(&self) {
        self.height.dispose();
        let _ = self.clock.try_dispose();
    }
}

impl Drop for ExpansionState {
    fn drop(&mut self) {
        self.dispose();
    }
}

impl ExpansionState {
    fn new() -> Self {
        let clock = AnimationController::new(Duration::from_millis(200));
        let height = Rc::new(CurvedAnimation::new(clock.clone(), Curve::Ease));
        let closed = Rc::new(Cell::new(true));
        let reached_end = DependencySource::default();
        clock.add_status_listener({
            let closed = closed.clone();
            let reached_end = reached_end.clone();
            move |status| {
                let dismissed = status == AnimationStatus::Dismissed;
                if closed.replace(dismissed) != dismissed && dismissed {
                    reached_end.notify();
                }
            }
        });
        Self {
            clock,
            height,
            fallback: ExpansibleController::new(),
            configured_expanded: Cell::new(None),
            target: Cell::new(None),
            closed,
            reached_end,
        }
    }

    fn build(&self, config: &Rc<Expansible>, context: &BuildContext<'_>) -> Widget {
        let controller = if let Some(controller) = &config.controller {
            controller.clone()
        } else {
            if self.configured_expanded.replace(Some(config.expanded)) != Some(config.expanded) {
                self.fallback.set_expanded(config.expanded);
            }
            self.fallback.clone()
        };
        let style = config.animation_style.as_ref();
        self.clock
            .set_duration(style.and_then(|s| s.duration).unwrap_or(config.duration));
        self.height.set_curves(
            style
                .and_then(|s| s.curve.clone())
                .unwrap_or_else(|| config.curve.clone()),
            style
                .and_then(|s| s.reverse_curve.clone())
                .or_else(|| config.reverse_curve.clone()),
        );
        let storage = config
            .page_storage_key
            .as_ref()
            .and_then(|key| PageStorage::maybe_of(context).map(|bucket| (bucket, key)));
        let previous = self.target.get();
        if previous.is_none()
            && let Some((bucket, key)) = &storage
            && let Some(saved) = bucket.read_state(*key).and_then(|value| value.as_bool())
        {
            controller.set_expanded(saved);
        }
        let expanded = controller.is_expanded();
        self.target.set(Some(expanded));
        if previous.is_none() {
            self.clock.set_value(if expanded { 1. } else { 0. });
        } else if previous != Some(expanded) {
            match (expanded, current_frame_time()) {
                (true, Some(now)) => self.clock.forward(now),
                (false, Some(now)) => self.clock.reverse(now),
                (true, None) => self.clock.forward_on_next_tick(),
                (false, None) => self.clock.reverse_on_next_tick(),
            };
            if let Some((bucket, key)) = storage {
                bucket.write_state(key, expanded);
            }
        }
        self.reached_end.track();
        let closed = !expanded && self.closed.get();
        let clock: DoubleAnimation = self.clock.clone().into();
        let child = config.body_builder.as_ref().map_or_else(
            || config.body.clone(),
            |builder| (builder.0)(context, clock.clone()),
        );
        let body: Widget = if closed && !config.maintain_state {
            SizedBox::shrink().into()
        } else {
            Offstage::new(TickerMode::new(!closed, child))
                .offstage(closed)
                .into()
        };
        let content = AnimatedBuilder::new(clock.clone(), {
            let config = config.clone();
            let height = self.height.clone();
            move |context, body| {
                let header = config.header_builder.as_ref().map_or_else(
                    || config.header.clone(),
                    |builder| (builder.0)(context, clock.clone()),
                );
                let body = ClipRect::new(
                    Align::new(Alignment::CENTER, body.expect("a stable body slot"))
                        .height_factor(height.value().max(0.)),
                )
                .into();
                if let Some(compose) = &config.compose {
                    (compose.0)(context, header, body, clock.clone())
                } else {
                    Column::new([header, body])
                        .main_axis_size(MainAxisSize::Min)
                        .into()
                }
            }
        })
        .child(body);
        Widget::environment_scope(ExpansionScope(controller), content.into())
    }
}

impl From<Expansible> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: Expansible) -> Self {
        let config = Rc::new(value);
        Widget::mount_scoped_builder(
            |_| ExpansionState::new(),
            move |state, context| state.build(&config, context),
        )
    }
}
