//! Flutter's `Hero` and `HeroMode` (`widgets/heroes.dart`), and the flight
//! machinery a navigator's hero controller drives: per-route hero
//! registries and the overlay where heroes fly between routes.

use std::{
    cell::{Cell, RefCell, RefMut},
    collections::HashMap,
    fmt,
    rc::{Rc, Weak},
};

use incular_animation::scheduler::{add_post_frame_callback, schedule_frame};
use incular_config::{Constraints, EdgeInsets};
use incular_core::{
    DiagnosticLevel, DiagnosticsNode, DiagnosticsTreeStyle, ErrorDiagnostic, FlutterError,
    FlutterErrorDetails, Lerp, Offset, Rect, Size, Transform, time::Instant,
};

use crate::animation_transitions::AnimationListenerState;
use crate::tree::{FrameDelegate, FrameGeometry, FrameTick, RetainedState};
use crate::{
    AnimationController, AnimationStatus, BuildContext, Builder, ConstrainedBox, Curve,
    CurvedAnimation, DoubleAnimation, IgnorePointer, MediaQuery, MediaQueryData, Offstage, Opacity,
    Positioned, SizedBox, Stack, TickerMode, Widget,
};

/// A hero's identity: heroes with the same tag in the routes of a
/// transition fly from one to the other.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct HeroTag(Rc<str>);

impl HeroTag {
    #[must_use]
    pub fn new(tag: impl AsRef<str>) -> Self {
        Self(Rc::from(tag.as_ref()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for HeroTag {
    fn from(tag: &str) -> Self {
        Self::new(tag)
    }
}

impl From<String> for HeroTag {
    fn from(tag: String) -> Self {
        Self::new(tag)
    }
}

impl From<u64> for HeroTag {
    fn from(tag: u64) -> Self {
        Self::new(tag.to_string())
    }
}

/// Flutter's `HeroFlightDirection`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeroFlightDirection {
    /// The flight towards a pushed route.
    Push,
    /// The flight back to the route a pop reveals.
    Pop,
}

/// A hero's rectangle over a flight: Flutter's `Tween<Rect?>`. The default
/// is `RectTween`, which interpolates the rectangles linearly.
#[derive(Clone)]
pub struct HeroRectTween {
    begin: Rect,
    end: Rect,
    lerp: Rc<dyn Fn(Rect, Rect, f32) -> Rect>,
}

impl HeroRectTween {
    /// Flutter's `RectTween`.
    #[must_use]
    pub fn linear(begin: Rect, end: Rect) -> Self {
        Self::custom(begin, end, |begin, end, t| begin.lerp(&end, t))
    }

    /// A tween whose `lerp` gives the rectangle at `t` from `begin` to `end`.
    #[must_use]
    pub fn custom(
        begin: Rect,
        end: Rect,
        lerp: impl Fn(Rect, Rect, f32) -> Rect + 'static,
    ) -> Self {
        Self {
            begin,
            end,
            lerp: Rc::new(lerp),
        }
    }

    #[must_use]
    pub fn begin(&self) -> Rect {
        self.begin
    }

    #[must_use]
    pub fn end(&self) -> Rect {
        self.end
    }

    /// Flutter's ReverseTween retains a custom path while swapping its
    /// endpoints. Calling the creator with swapped boxes is not equivalent.
    fn reversed(&self) -> Self {
        let lerp = self.lerp.clone();
        Self::custom(self.end, self.begin, move |begin, end, t| {
            lerp(end, begin, 1. - t)
        })
    }

    /// The rectangle at `t`: exactly `begin` at 0 and `end` at 1, as
    /// Flutter's `Tween.transform`.
    #[must_use]
    pub fn transform(&self, t: f32) -> Rect {
        if t == 0. {
            return self.begin;
        }
        if t == 1. {
            return self.end;
        }
        (self.lerp)(self.begin, self.end, t)
    }
}

impl fmt::Debug for HeroRectTween {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("HeroRectTween")
            .field("begin", &self.begin)
            .field("end", &self.end)
            .finish_non_exhaustive()
    }
}

/// Flutter's `CreateRectTween`.
pub type CreateRectTween = Rc<dyn Fn(Rect, Rect) -> HeroRectTween>;

/// What a [`HeroFlightShuttleBuilder`] builds the flying widget from.
#[derive(Clone)]
pub struct HeroShuttleContext {
    /// The curved route animation. Unlike the rectangle's progress, this
    /// runs from 1 toward 0 on a pop, just like the Flutter shuttle input.
    pub animation: f32,
    pub direction: HeroFlightDirection,
    /// The child of the hero the flight leaves.
    pub from_child: Widget,
    /// The child of the hero the flight lands on.
    pub to_child: Widget,
}

/// Compatibility builder receiving a scalar animation sample each frame.
/// The retained [`HeroAnimatedShuttleBuilder`] corresponds to Flutter's
/// live-animation shuttle builder.
pub type HeroFlightShuttleBuilder = Rc<dyn Fn(&BuildContext<'_>, &HeroShuttleContext) -> Widget>;

/// Inputs to a retained shuttle builder. The animation stays live after
/// construction and can drive the returned widget without rebuilding it.
#[derive(Clone)]
pub struct HeroAnimatedShuttleContext {
    /// The actual curved route animation, from 1 toward 0 on a pop.
    pub animation: DoubleAnimation,
    pub direction: HeroFlightDirection,
    pub from_child: Widget,
    pub to_child: Widget,
}

/// Builds one retained shuttle for a flight and receives live animation
/// updates through [`HeroAnimatedShuttleContext::animation`].
pub type HeroAnimatedShuttleBuilder =
    Rc<dyn Fn(&BuildContext<'_>, &HeroAnimatedShuttleContext) -> Widget>;

#[derive(Clone)]
enum ShuttleBuilder {
    Scalar(HeroFlightShuttleBuilder),
    Animated(HeroAnimatedShuttleBuilder),
}

/// Flutter's `HeroPlaceholderBuilder`: what a hero shows in its place while
/// it is in flight, given its size and child.
pub type HeroPlaceholderBuilder = Rc<dyn Fn(&BuildContext<'_>, Size, Widget) -> Widget>;

/// Flutter's `Hero`: a widget that flies to the hero with the same tag in
/// the next route when a navigator's hero controller sees a page route
/// transition.
#[derive(Clone)]
pub struct Hero {
    tag: HeroTag,
    child: Widget,
    create_rect_tween: Option<CreateRectTween>,
    flight_shuttle_builder: Option<ShuttleBuilder>,
    placeholder_builder: Option<HeroPlaceholderBuilder>,
    curve: Curve,
    reverse_curve: Option<Curve>,
    transition_on_user_gestures: bool,
}

impl Hero {
    #[must_use]
    pub fn new(tag: impl Into<HeroTag>, child: impl Into<Widget>) -> Self {
        Self {
            tag: tag.into(),
            child: child.into(),
            create_rect_tween: None,
            flight_shuttle_builder: None,
            placeholder_builder: None,
            curve: Curve::FastOutSlowIn,
            reverse_curve: None,
            transition_on_user_gestures: false,
        }
    }

    /// The flight's rectangle tween when this is the destination hero; it
    /// takes precedence over the controller's.
    #[must_use]
    pub fn create_rect_tween(
        mut self,
        create: impl Fn(Rect, Rect) -> HeroRectTween + 'static,
    ) -> Self {
        self.create_rect_tween = Some(Rc::new(create));
        self
    }

    /// The flying widget, rebuilt with a sampled scalar on each frame.
    /// Prefer [`Self::flight_shuttle_builder_with_animation`] to build once
    /// and keep a live animation. Either way, the destination's builder
    /// takes precedence over the departing hero's.
    #[must_use]
    pub fn flight_shuttle_builder(
        mut self,
        builder: impl Fn(&BuildContext<'_>, &HeroShuttleContext) -> Widget + 'static,
    ) -> Self {
        self.flight_shuttle_builder = Some(ShuttleBuilder::Scalar(Rc::new(builder)));
        self
    }

    /// Builds the flying widget once, retaining it through frame updates,
    /// gesture commits, and reversals of the same flight.
    #[must_use]
    pub fn flight_shuttle_builder_with_animation(
        mut self,
        builder: impl Fn(&BuildContext<'_>, &HeroAnimatedShuttleContext) -> Widget + 'static,
    ) -> Self {
        self.flight_shuttle_builder = Some(ShuttleBuilder::Animated(Rc::new(builder)));
        self
    }

    /// What this hero shows in its place during a flight. Without it the
    /// hero keeps its size and hides its child.
    #[must_use]
    pub fn placeholder_builder(
        mut self,
        builder: impl Fn(&BuildContext<'_>, Size, Widget) -> Widget + 'static,
    ) -> Self {
        self.placeholder_builder = Some(Rc::new(builder));
        self
    }

    /// The curve for a push flight ending at this hero. Defaults to
    /// `Curves.fastOutSlowIn`.
    #[must_use]
    pub fn curve(mut self, curve: Curve) -> Self {
        self.curve = curve;
        self
    }

    /// The route curve for a pop flight leaving this hero. The default is
    /// its forward curve flipped in both axes.
    #[must_use]
    pub fn reverse_curve(mut self, curve: impl Into<Option<Curve>>) -> Self {
        self.reverse_curve = curve.into();
        self
    }

    /// Whether the hero flies during a user-gesture route transition, such
    /// as the iOS back swipe. Defaults to false.
    #[must_use]
    pub fn transition_on_user_gestures(mut self, enabled: bool) -> Self {
        self.transition_on_user_gestures = enabled;
        self
    }
}

/// Flutter's `HeroMode`: with `enabled` false, the heroes below it do not
/// fly.
#[derive(Clone)]
pub struct HeroMode {
    enabled: bool,
    child: Widget,
}

impl HeroMode {
    #[must_use]
    pub fn new(enabled: bool, child: impl Into<Widget>) -> Self {
        Self {
            enabled,
            child: child.into(),
        }
    }
}

#[derive(Clone, Copy)]
struct HeroModeScope(bool);

thread_local! {
    static HERO_MODES: [Rc<HeroModeScope>; 2] = [
        Rc::new(HeroModeScope(false)),
        Rc::new(HeroModeScope(true)),
    ];
}

impl From<HeroMode> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: HeroMode) -> Self {
        Builder::new(move |context| {
            // Flutter stops traversal at the first disabled HeroMode. A
            // descendant cannot opt back in beneath that disabled subtree.
            let enabled = value.enabled
                && context
                    .depend_on::<HeroModeScope>()
                    .is_none_or(|mode| mode.0);
            let scope = HERO_MODES.with(|modes| modes[usize::from(enabled)].clone());
            Widget::shared_environment_scope(scope, value.child.clone())
        })
        .into()
    }
}

/// Records the laid-out box, not just a published paint layer. Flutter
/// measures a destination hero while its initial transition is invisible.
struct HeroBoxProbe {
    frame: FrameDelegate,
    geometry: Rc<HeroBoxGeometry>,
}

#[derive(Default)]
struct HeroBoxGeometry(Cell<Option<(Transform, Size)>>);

impl FrameTick for HeroBoxGeometry {
    fn tick(&self, _: Instant) -> bool {
        false
    }
    fn is_active(&self) -> bool {
        false
    }
    fn wants_geometry(&self) -> bool {
        true
    }

    fn geometry(&self, geometry: FrameGeometry) {
        self.0.set(
            geometry
                .in_painting_sliver_range
                .then_some((geometry.world_transform, geometry.layout_rect.size)),
        );
    }
}

impl HeroBoxProbe {
    fn new() -> Self {
        let geometry = Rc::new(HeroBoxGeometry::default());
        Self {
            frame: FrameDelegate::new(geometry.clone()),
            geometry,
        }
    }

    fn wrap(&self, child: Widget) -> Widget {
        Widget::frame_ticker(self.frame.clone(), child)
    }

    fn measured(&self) -> Option<(Transform, Size)> {
        self.geometry.0.get()
    }
}

/// One mounted hero.
struct HeroEntry {
    config: RefCell<Hero>,
    geometry: HeroBoxProbe,
    media: RefCell<Option<Rc<MediaQueryData>>>,
    routes: RefCell<Vec<Weak<RouteHeroesInner>>>,
    enabled: Cell<bool>,
    /// `_placeholderSize`.
    placeholder: Cell<Option<Size>>,
    /// `_shouldIncludeChild`.
    include_child: Cell<bool>,
    revision: RefCell<Rc<Cell<u64>>>,
}

impl HeroEntry {
    fn rebuild(&self) {
        let revision = self.revision.borrow().clone();
        revision.set(revision.get().wrapping_add(1));
    }

    /// The hero's box in its route's coordinates, once laid out:
    /// `_boundingBoxFor(hero, route.subtreeContext)`.
    fn location(&self, route: &RouteHeroesInner) -> Option<Rect> {
        let (hero, size) = self.geometry.measured()?;
        let content = route.content.measured()?.0.inverse()?;
        let rect = content
            .then(hero)
            .transform_rect_bbox(Rect::from_origin_size(Offset::ZERO, size));
        let finite = [
            rect.origin.x,
            rect.origin.y,
            rect.size.width,
            rect.size.height,
        ]
        .iter()
        .all(|value| value.is_finite());
        finite.then_some(rect)
    }

    /// `_HeroState.startFlight`.
    fn start_flight(&self, include_child: bool) {
        self.include_child.set(include_child);
        if let Some((_, size)) = self.geometry.measured() {
            self.placeholder.set(Some(size));
        }
        self.rebuild();
    }

    /// `_HeroState.endFlight`.
    fn end_flight(&self, keep_placeholder: bool) {
        if keep_placeholder || self.placeholder.get().is_none() {
            return;
        }
        self.placeholder.set(None);
        self.rebuild();
    }
}

struct HeroState(Rc<HeroEntry>);

impl RetainedState for HeroState {
    const DISPOSE_ON_UNMOUNT: bool = true;

    fn dispose(&self) {
        self.0.enabled.set(false);
        self.0.geometry.geometry.0.set(None);
        self.0.media.borrow_mut().take();
        self.0.routes.borrow_mut().clear();
    }

    fn rebind_revision(&self, revision: Rc<Cell<u64>>) {
        *self.0.revision.borrow_mut() = revision;
    }
}

struct HeroAncestor;

thread_local! {
    static HERO_ANCESTOR: Rc<HeroAncestor> = Rc::new(HeroAncestor);
}

impl From<Hero> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: Hero) -> Self {
        Widget::retained_builder(
            {
                let value = value.clone();
                move |revision| {
                    HeroState(Rc::new(HeroEntry {
                        config: RefCell::new(value.clone()),
                        geometry: HeroBoxProbe::new(),
                        media: RefCell::new(None),
                        routes: RefCell::new(Vec::new()),
                        enabled: Cell::new(true),
                        placeholder: Cell::new(None),
                        include_child: Cell::new(true),
                        revision: RefCell::new(revision),
                    }))
                }
            },
            move |state, context, _| {
                if cfg!(debug_assertions) && context.find_shared::<HeroAncestor>().is_some() {
                    return Widget::layout_configuration_failure(
                        "Hero",
                        "A Hero widget cannot be the descendant of another Hero widget.",
                    );
                }
                let entry = &state.0;
                *entry.config.borrow_mut() = value.clone();
                *entry.media.borrow_mut() = context.depend_on_shared::<MediaQueryData>();
                entry.enabled.set(
                    context
                        .depend_on::<HeroModeScope>()
                        .is_none_or(|mode| mode.0),
                );
                let mut registrations = entry.routes.borrow_mut();
                registrations.clear();
                let mut scope = context.depend_on_shared::<RouteHeroesScope>();
                while let Some(route_scope) = scope {
                    registrations.push(Rc::downgrade(&route_scope.route));
                    route_scope.route.register(entry);
                    scope = route_scope
                        .contributes_to_ancestor
                        .then(|| route_scope.ancestor.clone())
                        .flatten();
                }
                drop(registrations);
                let body = hero_body(entry, context);
                let body = if cfg!(debug_assertions) {
                    Widget::shared_environment_scope(HERO_ANCESTOR.with(Clone::clone), body)
                } else {
                    body
                };
                entry.geometry.wrap(body)
            },
            false,
        )
    }
}

/// `_HeroState.build`.
fn hero_body(entry: &HeroEntry, context: &BuildContext<'_>) -> Widget {
    let config = entry.config.borrow();
    let placeholder = entry.placeholder.get();
    if let (Some(size), Some(builder)) = (placeholder, &config.placeholder_builder) {
        return builder(context, size, config.child.clone());
    }
    if let Some(size) = placeholder
        && !entry.include_child.get()
    {
        return SizedBox::from_dimensions(Some(size.width), Some(size.height), None::<Widget>)
            .into();
    }
    let shown = placeholder.is_none();
    // Keep the same render-wrapper topology when an unconstrained Hero
    // becomes a tight placeholder. A dimensionless SizedBox optimizes
    // itself away and would remount the source's retained child here.
    ConstrainedBox::new(
        placeholder.map_or_else(Constraints::unbounded, Constraints::tight),
        Offstage::new(TickerMode::new(shown, config.child.clone())).offstage(!shown),
    )
    .into()
}

/// The heroes of one route, and where its content sits: Flutter finds them
/// below `ModalRoute.subtreeContext`.
struct RouteHeroesInner {
    heroes: RefCell<Vec<Weak<HeroEntry>>>,
    content: HeroBoxProbe,
    active: Cell<bool>,
    preparation: Cell<Option<u64>>,
    preparation_id: Cell<u64>,
}

impl RouteHeroesInner {
    fn register(self: &Rc<Self>, entry: &Rc<HeroEntry>) {
        let mut heroes = self.heroes.borrow_mut();
        heroes.retain(|hero| hero.strong_count() > 0);
        if !heroes.iter().any(|hero| hero.as_ptr() == Rc::as_ptr(entry)) {
            heroes.push(Rc::downgrade(entry));
        }
    }

    /// Drops the heroes that are gone or have moved to another route.
    fn live_heroes(self: &Rc<Self>) -> RefMut<'_, Vec<Weak<HeroEntry>>> {
        let mut heroes = self.heroes.borrow_mut();
        heroes.retain(|hero| {
            hero.upgrade().is_some_and(|hero| {
                hero.routes
                    .borrow()
                    .iter()
                    .any(|route| std::ptr::eq(route.as_ptr(), Rc::as_ptr(self)))
            })
        });
        heroes
    }

    /// Whether `entry` is one of this route's enabled heroes.
    fn enabled_member(self: &Rc<Self>, entry: &Rc<HeroEntry>) -> bool {
        self.live_heroes()
            .iter()
            .filter_map(Weak::upgrade)
            .any(|hero| Rc::ptr_eq(&hero, entry) && hero.enabled.get())
    }

    fn heroes(self: &Rc<Self>) -> HashMap<HeroTag, Rc<HeroEntry>> {
        self.collect_heroes(false, false)
            .expect("only flight collection reports duplicates")
    }

    /// `Hero._allHeroesFor`: validate each enabled tag at flight collection
    /// time, not on the build of an otherwise unrelated route.
    fn collect_heroes(
        self: &Rc<Self>,
        validate: bool,
        user_gesture: bool,
    ) -> Result<HashMap<HeroTag, Rc<HeroEntry>>, FlutterError> {
        let mut by_tag = HashMap::new();
        for hero in self.live_heroes().iter().filter_map(Weak::upgrade) {
            if !hero.enabled.get() {
                continue;
            }
            let tag = hero.config.borrow().tag.clone();
            if cfg!(debug_assertions) && validate && by_tag.contains_key(&tag) {
                return Err(duplicated_hero_tag(&tag));
            }
            if user_gesture && !hero.config.borrow().transition_on_user_gestures {
                // A previous ordinary flight may have hidden this Hero.
                // It stays in its route when it declines the gesture.
                hero.end_flight(false);
                continue;
            }
            by_tag.insert(tag, hero);
        }
        Ok(by_tag)
    }
}

fn duplicated_hero_tag(tag: &HeroTag) -> FlutterError {
    const OFFENDING_HERO: &str = "Here is the subtree for one of the offending heroes";
    FlutterError::try_from_parts([
        ErrorDiagnostic::new(
            "There are multiple heroes that share the same tag within a subtree.",
            DiagnosticLevel::Summary,
        ),
        ErrorDiagnostic::new(
            format!(
                "Within each subtree for which heroes are to be animated (i.e. a PageRoute subtree), each Hero must have a unique non-null tag.\nIn this case, multiple heroes had the following tag: {}",
                tag.as_str(),
            ),
            DiagnosticLevel::Info,
        ),
        ErrorDiagnostic::new(format!("{OFFENDING_HERO}: Hero"), DiagnosticLevel::Info)
            .with_node(
                DiagnosticsNode::new("Hero", "DiagnosticsProperty<StatefulElement>")
                    .named(OFFENDING_HERO)
                    .style(DiagnosticsTreeStyle::Dense)
                    .line_prefix("# "),
            ),
    ])
    .expect("one leading summary")
}

struct RouteHeroesScope {
    route: Rc<RouteHeroesInner>,
    ancestor: Option<Rc<Self>>,
    contributes_to_ancestor: bool,
}

/// The heroes of one route. A navigator wraps each route's content in
/// [`Self::scope`], inside its transition, so hero locations are in the
/// route's own coordinates as in Flutter.
#[derive(Clone)]
pub struct RouteHeroes(Rc<RouteHeroesInner>);

impl Default for RouteHeroes {
    fn default() -> Self {
        Self::new()
    }
}

impl RouteHeroes {
    #[must_use]
    pub fn new() -> Self {
        Self(Rc::new(RouteHeroesInner {
            heroes: RefCell::new(Vec::new()),
            content: HeroBoxProbe::new(),
            active: Cell::new(false),
            preparation: Cell::new(None),
            preparation_id: Cell::new(0),
        }))
    }

    /// Makes [`Self::scope`] register the route's heroes, once a hero
    /// controller observes its navigator.
    pub fn activate(&self) {
        self.0.active.set(true);
    }

    /// The route's content, with its heroes registered here once active.
    /// An inactive route's content is returned as it is.
    #[must_use]
    pub fn scope(&self, child: Widget) -> Widget {
        self.scope_nested(child, None)
    }

    /// An attached nested Navigator gives each route its own registry,
    /// even without a controller. Only its current PageRoute contributes
    /// Heroes to requesting ancestor routes.
    #[doc(hidden)]
    #[must_use]
    pub fn scope_nested(&self, child: Widget, ancestor_eligibility: Option<bool>) -> Widget {
        if let Some(contributes_to_ancestor) = ancestor_eligibility {
            let route = self.0.clone();
            return Builder::new(move |context| {
                let ancestor = context.depend_on_shared::<RouteHeroesScope>();
                Widget::shared_environment_scope(
                    Rc::new(RouteHeroesScope {
                        route: route.clone(),
                        ancestor,
                        contributes_to_ancestor,
                    }),
                    route.content.wrap(child.clone()),
                )
            })
            .into();
        }
        if !self.0.active.get() {
            return child;
        }
        Widget::shared_environment_scope(
            Rc::new(RouteHeroesScope {
                route: self.0.clone(),
                ancestor: None,
                contributes_to_ancestor: false,
            }),
            self.0.content.wrap(child),
        )
    }

    /// The first entrance layout measures the destination offstage.
    #[doc(hidden)]
    #[must_use]
    pub fn preparing_flight(&self) -> bool {
        self.0.preparation.get().is_some()
    }

    fn prepare_flight(&self) -> u64 {
        let id = self.0.preparation_id.get().wrapping_add(1);
        self.0.preparation_id.set(id);
        self.0.preparation.set(Some(id));
        id
    }

    fn finish_preparing(&self, id: u64) {
        if self.0.preparation.get() == Some(id) {
            self.0.preparation.set(None);
            schedule_frame();
        }
    }

    /// The tags of the route's enabled heroes.
    #[must_use]
    pub fn tags(&self) -> Vec<HeroTag> {
        self.0.heroes().into_keys().collect()
    }

    /// The location of the route's hero with `tag`, once laid out.
    #[must_use]
    pub fn location(&self, tag: &HeroTag) -> Option<Rect> {
        self.0.heroes().get(tag)?.location(&self.0)
    }

    /// Whether the hero with `tag` currently shows a placeholder.
    #[must_use]
    pub fn is_in_flight(&self, tag: &HeroTag) -> bool {
        self.0
            .heroes()
            .get(tag)
            .is_some_and(|hero| hero.placeholder.get().is_some())
    }
}

/// Inherited media is sampled at both mounted endpoints as the flight
/// starts, not from the Navigator overlay. Only padding is interpolated.
#[derive(Clone)]
struct ShuttleMedia {
    departing_padding: EdgeInsets,
    arrival: Rc<MediaQueryData>,
}

impl ShuttleMedia {
    fn from_endpoints(from: &HeroEntry, to: &HeroEntry) -> Option<Self> {
        let departing_padding = from.media.borrow().as_ref()?.safe_insets;
        let arrival = to.media.borrow().clone()?;
        Some(Self {
            departing_padding,
            arrival,
        })
    }

    fn wrap(&self, progress: f32, child: Widget) -> Widget {
        let mut data = self.arrival.as_ref().clone();
        data.safe_insets = self
            .departing_padding
            .lerp(&self.arrival.safe_insets, progress);
        MediaQuery::new(data, child).into()
    }
}

/// `_HeroFlightManifest`.
#[derive(Clone)]
struct Manifest {
    direction: HeroFlightDirection,
    animation: AnimationController,
    gesture: Option<Rc<Cell<bool>>>,
    from_hero: Rc<HeroEntry>,
    to_hero: Rc<HeroEntry>,
    from_route: RouteHeroes,
    to_route: RouteHeroes,
    create_rect_tween: Option<CreateRectTween>,
    default_shuttle_media: Option<ShuttleMedia>,
    curve: Curve,
}

impl Manifest {
    /// The shuttle gets the curved route animation. The rectangle uses
    /// Flutter's ReverseAnimation of that animation for a pop.
    fn value(&self) -> f32 {
        self.curve.apply(self.animation.value())
    }

    fn progress(&self) -> f32 {
        let value = self.value();
        match self.direction {
            HeroFlightDirection::Push => value,
            HeroFlightDirection::Pop => 1. - value,
        }
    }

    /// `createHeroRectTween`: the destination hero's, the controller's, or
    /// a linear tween.
    fn tween(&self, begin: Rect, end: Rect) -> HeroRectTween {
        let create = self
            .to_hero
            .config
            .borrow()
            .create_rect_tween
            .clone()
            .or_else(|| self.create_rect_tween.clone());
        create.map_or_else(
            || HeroRectTween::linear(begin, end),
            |create| create(begin, end),
        )
    }

    fn build_shuttle(&self, context: &BuildContext<'_>) -> (Widget, bool) {
        let to = self.to_hero.config.borrow().clone();
        let from = self.from_hero.config.borrow().clone();
        let builder = to
            .flight_shuttle_builder
            .clone()
            .or(from.flight_shuttle_builder.clone());
        match builder {
            Some(ShuttleBuilder::Scalar(builder)) => (
                builder(
                    context,
                    &HeroShuttleContext {
                        animation: self.value(),
                        direction: self.direction,
                        from_child: from.child,
                        to_child: to.child,
                    },
                ),
                false,
            ),
            Some(ShuttleBuilder::Animated(builder)) => {
                let animation = DoubleAnimation::from(CurvedAnimation::new(
                    DoubleAnimation::from(self.animation.clone()),
                    self.curve.clone(),
                ));
                let widget = builder(
                    context,
                    &HeroAnimatedShuttleContext {
                        animation,
                        direction: self.direction,
                        from_child: from.child,
                        to_child: to.child,
                    },
                );
                (widget, true)
            }
            None => (
                match &self.default_shuttle_media {
                    Some(media) => media.wrap(self.progress(), to.child),
                    None => to.child,
                },
                false,
            ),
        }
    }
}

/// `_HeroFlight`.
struct Flight {
    manifest: Manifest,
    tween: HeroRectTween,
    // A new push can pick up a pop partway through its reversed tween.
    redirected_progress: Option<f32>,
    // Flutter retains the overlay child on a reversal. Keep the original
    // shuttle inputs (including its animation) so both the retained child
    // key and its direction survive this change of flight manifest.
    retained_shuttle: Option<Manifest>,
    cached_shuttle: Option<Widget>,
    /// The animation value where the destination hero went away, after
    /// which the shuttle fades out.
    fade_from: Option<f32>,
    aborted: bool,
}

impl Flight {
    /// `start`.
    fn start(manifest: Manifest, from: Rect, to: Rect) -> Self {
        let tween = manifest.tween(from, to);
        manifest
            .from_hero
            .start_flight(manifest.direction == HeroFlightDirection::Push);
        manifest.to_hero.start_flight(false);
        Self {
            manifest,
            tween,
            redirected_progress: None,
            retained_shuttle: None,
            cached_shuttle: None,
            fade_from: None,
            aborted: false,
        }
    }

    fn shuttle(&mut self, context: &BuildContext<'_>) -> Widget {
        if let Some(widget) = &self.cached_shuttle {
            return widget.clone();
        }
        let (widget, cache) = self
            .retained_shuttle
            .as_ref()
            .unwrap_or(&self.manifest)
            .build_shuttle(context);
        if cache {
            self.cached_shuttle = Some(widget.clone());
        }
        widget
    }

    fn progress(&self) -> f32 {
        let progress = self.manifest.progress();
        self.redirected_progress
            .map_or(progress, |begin| begin + (1. - begin) * progress)
    }

    /// A changed route redirects an existing flight. A pop that
    /// interrupts its own push has to retrace the original path instead
    /// of interpolating a new rectangle from the current position.
    fn divert(&mut self, manifest: Manifest, to: Rect) {
        let retrace = self.manifest.direction == HeroFlightDirection::Push
            && manifest.direction == HeroFlightDirection::Pop
            && self.manifest.animation == manifest.animation
            && Rc::ptr_eq(&self.manifest.from_route.0, &manifest.to_route.0)
            && Rc::ptr_eq(&self.manifest.to_route.0, &manifest.from_route.0);
        if retrace {
            self.tween = self.tween.reversed();
            self.redirected_progress = None;
            self.retained_shuttle
                .get_or_insert_with(|| self.manifest.clone());
            // An outlet may replace its wrapper as a route leaves. Ensure
            // both newly mounted hero entries are hidden, and preserve the
            // destination child state that the original push retained.
            manifest
                .from_hero
                .start_flight(self.manifest.to_hero.include_child.get());
            manifest
                .to_hero
                .start_flight(self.manifest.from_hero.include_child.get());
            self.manifest = manifest;
            return;
        }
        if self.manifest.direction == HeroFlightDirection::Pop
            && manifest.direction == HeroFlightDirection::Push
            && Rc::ptr_eq(&self.manifest.to_route.0, &manifest.from_route.0)
        {
            // Continue at the previous route's curved animation value,
            // moving toward one on the new push. The already mounted
            // shuttle stays in its overlay entry.
            self.redirected_progress = Some(self.manifest.value());
            self.retained_shuttle
                .get_or_insert_with(|| self.manifest.clone());
            let end = if Rc::ptr_eq(&self.manifest.from_hero, &manifest.to_hero) {
                self.tween.begin()
            } else {
                self.manifest.from_hero.end_flight(true);
                to
            };
            self.tween = self.manifest.tween(self.tween.end(), end);
            manifest
                .from_hero
                .start_flight(self.manifest.to_hero.include_child.get());
            manifest.to_hero.start_flight(false);
            self.manifest = manifest;
            return;
        }
        self.retained_shuttle = None;
        self.cached_shuttle = None;
        let here = self.tween.transform(self.progress());
        self.redirected_progress = None;
        self.tween = self.manifest.tween(here, to);
        self.manifest.from_hero.end_flight(true);
        self.manifest.to_hero.end_flight(true);
        manifest
            .from_hero
            .start_flight(manifest.direction == HeroFlightDirection::Push);
        manifest.to_hero.start_flight(false);
        self.manifest = manifest;
    }

    /// `onTick`: follows the destination hero if it moves, and fades the
    /// shuttle out from the moment it goes away.
    fn tick(&mut self) {
        let origin = if self.aborted
            || !self
                .manifest
                .to_route
                .0
                .enabled_member(&self.manifest.to_hero)
        {
            None
        } else {
            self.manifest
                .to_hero
                .location(&self.manifest.to_route.0)
                .map(|rect| rect.origin)
        };
        match origin {
            Some(origin) => {
                if origin != self.tween.end().origin {
                    let end = Rect::from_origin_size(origin, self.tween.end().size);
                    self.tween = self.manifest.tween(self.tween.begin(), end);
                }
            }
            None if self.fade_from.is_none() => {
                self.fade_from = Some(self.progress());
            }
            None => {}
        }
        self.aborted = origin.is_none();
    }

    /// `_heroOpacity`: 1, or `1 - Interval(fade_from, 1)` once fading.
    fn opacity(&self) -> f32 {
        let Some(start) = self.fade_from else {
            return 1.;
        };
        let value = self.progress();
        if start >= 1. {
            return 0.;
        }
        1. - ((value - start) / (1. - start)).clamp(0., 1.)
    }

    fn is_animating(&self) -> bool {
        self.manifest
            .gesture
            .as_ref()
            .is_some_and(|active| active.get())
            || matches!(
                self.manifest.animation.status(),
                AnimationStatus::Forward | AnimationStatus::Reverse
            )
    }

    /// `_performAnimationUpdate` at a stop. A pop drives the flight through
    /// `ReverseAnimation(manifest.animation)` in Flutter (heroes.dart, start),
    /// so the keep-placeholder decisions read the reversed status.
    fn end(&self) {
        let status = match (self.manifest.direction, self.manifest.animation.status()) {
            (HeroFlightDirection::Pop, AnimationStatus::Completed) => AnimationStatus::Dismissed,
            (HeroFlightDirection::Pop, AnimationStatus::Dismissed) => AnimationStatus::Completed,
            (_, status) => status,
        };
        self.manifest
            .from_hero
            .end_flight(status == AnimationStatus::Completed);
        self.manifest
            .to_hero
            .end_flight(status == AnimationStatus::Dismissed);
    }
}

/// A route transition waiting for its routes to be laid out: Flutter's
/// post-frame `_startHeroTransition`.
struct PendingTransition {
    from: RouteHeroes,
    to: RouteHeroes,
    direction: Option<HeroFlightDirection>,
    animation: AnimationController,
    gesture: Option<Rc<Cell<bool>>>,
    create_rect_tween: Option<CreateRectTween>,
}

struct FlightDriver {
    animation: AnimationController,
    status_listener: usize,
}

impl Drop for FlightDriver {
    fn drop(&mut self) {
        self.animation.remove_status_listener(self.status_listener);
    }
}

struct FlightsInner {
    flights: RefCell<HashMap<HeroTag, Flight>>,
    driver: RefCell<Option<FlightDriver>>,
    gesture: RefCell<Option<Rc<Cell<bool>>>>,
    revision: RefCell<Rc<Cell<u64>>>,
}

/// The flights of one navigator: Flutter's `HeroController` without the
/// route bookkeeping, which belongs to the navigator. [`Self::overlay`]
/// goes above the navigator's routes, where the heroes fly.
#[derive(Clone)]
pub struct HeroFlights(Rc<FlightsInner>);

impl Default for HeroFlights {
    fn default() -> Self {
        Self(Rc::new(FlightsInner {
            flights: RefCell::new(HashMap::new()),
            driver: RefCell::new(None),
            gesture: RefCell::new(None),
            revision: RefCell::new(Rc::new(Cell::new(0))),
        }))
    }
}

impl HeroFlights {
    /// `_maybeStartHeroTransition` once the flight type is known: the
    /// transition from `from` to `to` starts when both are laid out, driven
    /// by `animation`. Without a direction, existing flights of the tags
    /// abort and the destination heroes leave their placeholders.
    pub fn transition(
        &self,
        from: &RouteHeroes,
        to: &RouteHeroes,
        direction: Option<HeroFlightDirection>,
        animation: AnimationController,
        create_rect_tween: Option<CreateRectTween>,
    ) {
        let pending = PendingTransition {
            from: from.clone(),
            to: to.clone(),
            direction,
            animation: animation.clone(),
            gesture: None,
            create_rect_tween,
        };
        if direction.is_none() {
            // Nothing flies, so nothing waits for geometry: the revealed
            // route shows its heroes in its first frame.
            self.start(&pending);
            self.invalidate_overlay();
        } else {
            self.set_driver(animation.clone());
            self.invalidate_overlay();
            let preparation = (direction == Some(HeroFlightDirection::Push)
                && animation.value() == 0.)
                .then(|| pending.to.prepare_flight());
            let flights = Rc::downgrade(&self.0);
            // A controller may call its listeners several times in a
            // frame, before either route's new geometry is available.
            // Flutter measures the two heroes after that frame's paint.
            add_post_frame_callback(move |_| {
                if let Some(id) = preparation {
                    pending.to.finish_preparing(id);
                }
                if let Some(inner) = flights.upgrade()
                    && pending.animation.is_animating()
                {
                    let flights = Self(inner);
                    flights.start(&pending);
                    flights.invalidate_overlay();
                    schedule_frame();
                }
            });
        }
    }

    /// Starts a gesture-driven return using already measured geometry
    /// when possible, so the first moved frame can paint the shuttle.
    pub fn start_user_gesture(
        &self,
        from: &RouteHeroes,
        to: &RouteHeroes,
        animation: AnimationController,
        create_rect_tween: Option<CreateRectTween>,
        can_measure_now: bool,
    ) {
        self.finish_user_gesture();
        let gesture = Rc::new(Cell::new(true));
        *self.0.gesture.borrow_mut() = Some(gesture.clone());
        self.set_driver(animation.clone());
        let pending = PendingTransition {
            from: from.clone(),
            to: to.clone(),
            direction: Some(HeroFlightDirection::Pop),
            animation,
            gesture: Some(gesture.clone()),
            create_rect_tween,
        };
        if can_measure_now && to.0.content.measured().is_some() {
            self.start(&pending);
            self.invalidate_overlay();
            schedule_frame();
        } else {
            let flights = Rc::downgrade(&self.0);
            add_post_frame_callback(move |_| {
                if gesture.get()
                    && let Some(flights) = flights.upgrade()
                {
                    let flights = Self(flights);
                    flights.start(&pending);
                    flights.invalidate_overlay();
                    schedule_frame();
                }
            });
        }
    }

    /// Lets the committed or canceled route animation finish the
    /// shuttle. A gesture that never left an endpoint cleans up now.
    pub fn finish_user_gesture(&self) {
        if let Some(gesture) = self.0.gesture.borrow_mut().take() {
            gesture.set(false);
            self.advance();
            self.invalidate_overlay();
            schedule_frame();
        }
    }

    fn set_driver(&self, animation: AnimationController) {
        let mut driver = self.0.driver.borrow_mut();
        if driver
            .as_ref()
            .is_some_and(|driver| driver.animation == animation)
        {
            return;
        }
        let flights = Rc::downgrade(&self.0);
        let status_listener = animation.add_status_listener(move |status| {
            // Reversing at zero (or stopping at an already-reached
            // endpoint) can move status without emitting a value change.
            if !status.is_animating()
                && let Some(inner) = flights.upgrade()
            {
                let flights = Self(inner);
                flights.advance();
                flights.invalidate_overlay();
            }
        });
        *driver = Some(FlightDriver {
            animation,
            status_listener,
        });
    }

    fn invalidate_overlay(&self) {
        let revision = self.0.revision.borrow();
        revision.set(revision.get().wrapping_add(1));
    }

    /// The tags in flight.
    #[must_use]
    pub fn tags(&self) -> Vec<HeroTag> {
        self.0.flights.borrow().keys().cloned().collect()
    }

    /// `_startHeroTransition`.
    fn start(&self, pending: &PendingTransition) {
        let user_gesture = pending.gesture.is_some();
        let (from_heroes, mut to_heroes) = match pending
            .from
            .0
            .collect_heroes(true, user_gesture)
            .and_then(|from| {
                pending
                    .to
                    .0
                    .collect_heroes(true, user_gesture)
                    .map(|to| (from, to))
            }) {
            Ok(heroes) => heroes,
            Err(error) => {
                FlutterError::report_error(
                    &FlutterErrorDetails::from_flutter_error(error).library("scheduler library"),
                );
                return;
            }
        };
        let mut flights = self.0.flights.borrow_mut();
        for (tag, from_hero) in from_heroes {
            let existing = flights.contains_key(&tag);
            let manifest = match (to_heroes.get(&tag), pending.direction) {
                (Some(to_hero), Some(direction)) => {
                    let spec = match direction {
                        HeroFlightDirection::Push => to_hero.config.borrow(),
                        HeroFlightDirection::Pop => from_hero.config.borrow(),
                    };
                    let curve = if direction == HeroFlightDirection::Pop && !existing {
                        spec.reverse_curve
                            .clone()
                            .unwrap_or_else(|| spec.curve.clone().flipped())
                    } else {
                        spec.curve.clone()
                    };
                    Some(Manifest {
                        direction,
                        animation: pending.animation.clone(),
                        gesture: pending.gesture.clone(),
                        from_hero: from_hero.clone(),
                        to_hero: to_hero.clone(),
                        from_route: pending.from.clone(),
                        to_route: pending.to.clone(),
                        create_rect_tween: pending.create_rect_tween.clone(),
                        default_shuttle_media: ShuttleMedia::from_endpoints(&from_hero, to_hero),
                        curve,
                    })
                }
                _ => None,
            };
            // `isValid`: the destination is laid out, and so is the origin
            // unless the flight is diverted.
            let locations = manifest.as_ref().and_then(|manifest| {
                let to = manifest.to_hero.location(&manifest.to_route.0)?;
                let from = manifest.from_hero.location(&manifest.from_route.0);
                (existing || from.is_some()).then_some((from, to))
            });
            match (manifest, locations) {
                (Some(manifest), Some((from, to))) => {
                    to_heroes.remove(&tag);
                    match flights.get_mut(&tag) {
                        Some(flight) => flight.divert(manifest, to),
                        None => {
                            let from = from.expect("an undiverted flight has an origin");
                            flights.insert(tag, Flight::start(manifest, from, to));
                        }
                    }
                }
                _ => {
                    if let Some(flight) = flights.get_mut(&tag) {
                        flight.aborted = true;
                    }
                }
            }
        }
        for hero in to_heroes.values() {
            hero.end_flight(false);
        }
    }

    /// Ends completed flights before the frame builds, so the heroes
    /// change in the same frame as their shuttles.
    fn advance(&self) {
        self.0.flights.borrow_mut().retain(|_, flight| {
            if flight.is_animating() {
                return true;
            }
            flight.end();
            false
        });
    }

    /// Follows the destinations and builds the shuttles.
    fn build(&self, context: &BuildContext<'_>) -> Widget {
        let mut flights = self.0.flights.borrow_mut();
        let mut shuttles = Vec::with_capacity(flights.len());
        for flight in flights.values_mut() {
            flight.tick();
            let rect = flight.tween.transform(flight.progress());
            shuttles.push(Widget::from(
                Positioned::new(IgnorePointer::new(Opacity::new(
                    flight.opacity(),
                    flight.shuttle(context),
                )))
                .left(rect.origin.x)
                .top(rect.origin.y)
                .width(rect.size.width)
                .height(rect.size.height),
            ));
        }
        Stack::new(shuttles).into()
    }

    /// The layer the heroes fly in, to be placed above the navigator's
    /// routes and sized like them.
    #[must_use]
    pub fn overlay(&self) -> Widget {
        let flights = self.clone();
        Widget::retained_builder(
            |revision| OverlayState(AnimationListenerState::new(revision)),
            move |state, context, _| {
                *flights.0.revision.borrow_mut() = state.0.revision();
                let content = flights.build(context);
                let driver = flights
                    .0
                    .driver
                    .borrow()
                    .as_ref()
                    .map(|driver| driver.animation.clone());
                match driver {
                    Some(driver) => {
                        let weak = Rc::downgrade(&flights.0);
                        state.0.listen(&driver, move || {
                            if let Some(flights) = weak.upgrade() {
                                HeroFlights(flights).advance();
                            }
                        });
                        Widget::animation_ticker_with_revision(
                            driver,
                            false,
                            state.0.revision(),
                            content,
                        )
                    }
                    None => content,
                }
            },
            false,
        )
    }
}

struct OverlayState(AnimationListenerState);

impl RetainedState for OverlayState {
    fn rebind_revision(&self, revision: Rc<Cell<u64>>) {
        self.0.rebind_revision(revision);
    }
}
