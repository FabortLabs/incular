use std::hash::{Hash, Hasher};

use crate::ballistic::{FlingSimulation, ScrollSpring, ScrollTolerance};
use crate::physics_chain::{Ancestors, Link, ScrollPhysicsKind};
use crate::{
    attachment::{MetricWriteError, ViewportMetricsUpdate},
    controller::{ScrollController, ScrollState},
    notifications::ScrollNotificationType,
    restoration::{ScrollRestoration, persist_scroll_offset},
};

/// Flutter `kTouchSlop`: the default `ScrollPhysics.minFlingDistance`.
const TOUCH_SLOP: f32 = 18.;
/// Flutter `kMinFlingVelocity`.
const MIN_FLING_VELOCITY: f32 = 50.;
/// Flutter `kMaxFlingVelocity`.
const MAX_FLING_VELOCITY: f32 = 8000.;

/// Flutter `BouncingScrollPhysics.applyPhysicsToUserOffset`, taking and
/// returning a scroll-offset delta. Flutter's version works on the finger's
/// delta, which is the negation: the offset grows as the finger moves back.
fn bouncing_user_offset(
    rate: ScrollDecelerationRate,
    pixels: f32,
    offset: f32,
    min: f32,
    max: f32,
    viewport: f32,
) -> f32 {
    if offset == 0. || (pixels >= min && pixels <= max) {
        return offset;
    }
    -bouncing_finger_offset(rate, pixels, -offset, min, max, viewport)
}

fn bouncing_finger_offset(
    rate: ScrollDecelerationRate,
    pixels: f32,
    offset: f32,
    min: f32,
    max: f32,
    viewport: f32,
) -> f32 {
    let past_start = (min - pixels).max(0.);
    let past_end = (pixels - max).max(0.);
    let past = past_start.max(past_end);
    let easing = (past_start > 0. && offset < 0.) || (past_end > 0. && offset > 0.);
    let fraction = |overscroll: f32| {
        if viewport > 0. {
            overscroll / viewport
        } else {
            0.
        }
    };
    // Apply less resistance when easing the overscroll than when tensioning.
    let friction = rate.friction_factor(fraction(if easing { past - offset.abs() } else { past }));
    let direction = offset.signum();
    if easing && rate == ScrollDecelerationRate::Fast {
        return direction * offset.abs();
    }
    direction * apply_friction(past, offset.abs(), friction)
}

/// Flutter `BouncingScrollPhysics._applyFriction`.
fn apply_friction(extent_outside: f32, abs_delta: f32, gamma: f32) -> f32 {
    let mut total = 0.;
    let mut remaining = abs_delta;
    if extent_outside > 0. {
        let delta_to_limit = extent_outside / gamma;
        if remaining < delta_to_limit {
            return remaining * gamma;
        }
        total += extent_outside;
        remaining -= delta_to_limit;
    }
    total + remaining
}

/// Snapshot carried from the locked extent commit to the unlocked
/// notification phase, so every publication path dispatches from the
/// same committed values.
pub(crate) struct ExtentPublication {
    pub(crate) persistence: Option<(Option<ScrollRestoration>, f32)>,
    pub(crate) content: f32,
    pub(crate) viewport: f32,
    pub(crate) old_content: f32,
    pub(crate) old_viewport: f32,
    pub(crate) old_offset: f32,
    notify_offset_change: bool,
    explicit_bounds_changed: bool,
    first_viewport_publication: bool,
}

/// The default clamping policy used by native desktop/mobile views.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClampingScrollPhysics;
impl ClampingScrollPhysics {
    #[must_use]
    pub fn apply(self, current: f32, delta: f32, min: f32, max: f32) -> f32 {
        (current + delta).clamp(min.min(max), max.max(min))
    }
}

/// Whether a policy participates in a gesture when there is no scroll range.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Scrollability {
    /// Accept a gesture only when a position can move.
    #[default]
    WhenScrollable,
    /// Accept a gesture even for a zero-length range (useful for pull effects).
    Always,
    /// Never consume a gesture.
    Never,
}

/// Flutter `ScrollDecelerationRate`: how quickly a bouncing scroll slows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ScrollDecelerationRate {
    /// The iOS-like default.
    #[default]
    Normal,
    /// Faster deceleration with harder overscroll resistance.
    Fast,
}

impl ScrollDecelerationRate {
    fn friction_factor(self, overscroll_fraction: f32) -> f32 {
        let normal = match self {
            Self::Fast => 0.26,
            Self::Normal => 0.52,
        };
        (1. - overscroll_fraction).powi(2) * normal
    }
}

/// Clamping boundary conditions are only evaluated for a new position.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RedundantBoundaryRequest {
    pub physics: ScrollPhysics,
    pub metrics: crate::ScrollMetrics,
    pub proposed_position: f32,
}

impl std::fmt::Display for RedundantBoundaryRequest {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "ClampingScrollPhysics.apply_boundary_conditions: proposed position {} equals the current position; evaluate only when pixels change",
            self.proposed_position,
        )
    }
}

impl std::error::Error for RedundantBoundaryRequest {}

/// Boundary behavior for the unified [`ScrollPhysics`] policy.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BoundaryPhysics {
    /// Clamp at the content bounds and return the unused delta to a parent
    /// coordinator.
    #[default]
    Clamping,
    /// Flutter `BouncingScrollPhysics`: the position may leave the content
    /// bounds under growing resistance and a spring returns it.
    Bouncing {
        /// Flutter `BouncingScrollPhysics.decelerationRate`.
        deceleration_rate: ScrollDecelerationRate,
    },
}

/// Optional deterministic settle target after wheel/drag momentum ends.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum SnapPhysics {
    #[default]
    None,
    Page {
        extent: f32,
    },
    /// A page whose extent is the viewport's current main-axis dimension.
    /// This is the policy used by a Flutter-style `PageView` with static
    /// children; unlike a fixed page extent it remains correct after a window
    /// resize.
    PageViewport,
    FixedExtent {
        extent: f32,
    },
}

impl Hash for SnapPhysics {
    fn hash<H: Hasher>(&self, state: &mut H) {
        std::mem::discriminant(self).hash(state);
        if let Self::Page { extent } | Self::FixedExtent { extent } = *self {
            hashable_float_bits(extent).hash(state);
        }
    }
}

// Rust numeric equality treats negative and positive zero as the same.
// NaNs need not collide because they are not equal under PartialEq.
fn hashable_float_bits(value: f32) -> u32 {
    if value == 0. { 0 } else { value.to_bits() }
}

/// Result of one policy application. `unconsumed` is deliberately explicit so
/// nested viewports transfer a delta once, rather than applying it to every
/// ancestor.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScrollDelta {
    pub position: f32,
    pub consumed: f32,
    pub unconsumed: f32,
    pub overscroll: f32,
    pub accepted: bool,
}

/// One monotonic-frame spring integration result for bouncing scroll.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScrollSpringStep {
    pub position: f32,
    pub velocity: f32,
    pub settled: bool,
}

/// A metrics-aware factory for a custom release simulation.
pub type ScrollBallisticFactory = fn(crate::ScrollMetrics, f32) -> Option<FlingSimulation>;

#[derive(Clone, Copy, Debug)]
struct BallisticFactory(ScrollBallisticFactory);

/// Decides when a scrolling position should defer expensive content work.
/// Receives logical velocity, the current position, and the longest
/// physical side of the view.
pub type ScrollDeferredLoadingHeuristic = fn(f32, crate::ScrollMetrics, f32) -> bool;

#[derive(Clone, Copy, Debug)]
struct DeferredLoadingHeuristic(ScrollDeferredLoadingHeuristic);

impl PartialEq for DeferredLoadingHeuristic {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::fn_addr_eq(self.0, other.0)
    }
}

impl PartialEq for BallisticFactory {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::fn_addr_eq(self.0, other.0)
    }
}

/// Rust-native composable scroll policy. It replaces a hierarchy of widget
/// subclasses with independent scrollability, boundary, and snap choices.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollPhysics {
    /// Effective acceptance of user offsets after policy composition.
    pub scrollability: Scrollability,
    pub boundary: BoundaryPhysics,
    pub snap: SnapPhysics,
    // Always/NeverScrollable override acceptance, not platform boundaries.
    inherit_boundary: bool,
    // An ancestor can reject input without setting either local allow flag.
    inherited_never_scrollability: bool,
    // Clamping supplies bounds and ballistics, but can inherit the input
    // response of a bouncing ancestor.
    inherited_bounce: Option<ScrollDecelerationRate>,
    // Selection scrolling delegates even when this policy owns release.
    inherited_page_edge_block: bool,
    // Implicit reveal does not delegate to an inherited snap policy.
    snap_is_inherited: bool,
    // A page policy delegates to its parent only at an outward edge.
    ballistic_factory_at_page_edge_only: bool,
    maintain_range: bool,
    /// Device pixel ratio that scales the tolerances (Flutter reads it from
    /// `ScrollMetrics.devicePixelRatio`).
    device_pixel_ratio: f32,
    page_geometry_fraction: Option<f32>,
    implicit_scrolling: Option<bool>,
    ballistic_factory: Option<BallisticFactory>,
    deferred_loading_heuristic: Option<DeferredLoadingHeuristic>,
    // The composition order Flutter keeps as a parent chain: this policy's
    // own kind, then its interned ancestors.
    kind: Link,
    ancestors: Ancestors,
}

fn points_outward_at_extent(position: f32, velocity: f32, leading: f32, trailing: f32) -> bool {
    (velocity <= 0. && position <= leading) || (velocity >= 0. && position >= trailing)
}

impl Hash for ScrollPhysics {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.scrollability.hash(state);
        self.boundary.hash(state);
        self.snap.hash(state);
        self.inherit_boundary.hash(state);
        self.inherited_never_scrollability.hash(state);
        self.inherited_bounce.hash(state);
        self.inherited_page_edge_block.hash(state);
        self.snap_is_inherited.hash(state);
        self.ballistic_factory_at_page_edge_only.hash(state);
        self.maintain_range.hash(state);
        hashable_float_bits(self.device_pixel_ratio).hash(state);
        self.page_geometry_fraction
            .map(hashable_float_bits)
            .hash(state);
        self.implicit_scrolling.hash(state);
        self.ballistic_factory
            .map(|factory| factory.0 as usize)
            .hash(state);
        self.deferred_loading_heuristic
            .map(|policy| policy.0 as usize)
            .hash(state);
        self.kind.hash(state);
        self.ancestors.hash(state);
    }
}

/// Flutter's `toString`: the composed policies, nearest first, joined by
/// `" -> "`, such as `BouncingScrollPhysics -> ClampingScrollPhysics`.
impl std::fmt::Display for ScrollPhysics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (index, kind) in self.chain().into_iter().enumerate() {
            if index > 0 {
                f.write_str(" -> ")?;
            }
            f.write_str(kind.name())?;
        }
        Ok(())
    }
}

impl Default for ScrollPhysics {
    fn default() -> Self {
        Self::clamping()
    }
}

impl ScrollPhysics {
    /// Flutter's `ClampingScrollPhysics()`.
    pub const CLAMPING: Self = Self::clamping();
    /// Flutter's `BouncingScrollPhysics()`.
    pub const BOUNCING: Self = Self::clamping().bouncing();
    /// Flutter's `PageScrollPhysics()`: page release with inherited bounds.
    pub const PAGE: Self = Self {
        inherit_boundary: true,
        ..Self::clamping().page()
    };
    /// Flutter's `NeverScrollableScrollPhysics()`: no user scrolling.
    pub const NEVER_SCROLLABLE: Self = Self {
        inherit_boundary: true,
        ..Self::clamping().never_scrollable()
    };
    /// Flutter's `AlwaysScrollableScrollPhysics()`: user scrolling even when
    /// the content fits, using the ambient viewport's boundary physics.
    pub const ALWAYS_SCROLLABLE: Self = Self {
        inherit_boundary: true,
        ..Self::clamping().always_scrollable()
    };

    #[must_use]
    pub const fn clamping() -> Self {
        Self {
            scrollability: Scrollability::WhenScrollable,
            boundary: BoundaryPhysics::Clamping,
            snap: SnapPhysics::None,
            inherit_boundary: false,
            inherited_never_scrollability: false,
            inherited_bounce: None,
            inherited_page_edge_block: false,
            snap_is_inherited: false,
            ballistic_factory_at_page_edge_only: false,
            maintain_range: false,
            device_pixel_ratio: 1.,
            page_geometry_fraction: None,
            implicit_scrolling: None,
            ballistic_factory: None,
            deferred_loading_heuristic: None,
            kind: Link::Clamping,
            ancestors: Ancestors::NONE,
        }
    }

    /// An application policy named `label`, Flutter's custom
    /// `ScrollPhysics` subclass. Alone it changes nothing: it takes its
    /// boundary, release and scrollability from its parent or, without one,
    /// from the scroll view's ambient behavior. Add the hooks that make it
    /// custom, such as [`with_ballistic_factory`](Self::with_ballistic_factory),
    /// and compose it with [`apply_to`](Self::apply_to). The label names it
    /// in [`chain`](Self::chain) and `Display`, and decides together with
    /// its hooks whether a replacement [should update](Self::should_update)
    /// the position.
    #[must_use]
    pub fn custom(label: &'static str) -> Self {
        Self {
            inherit_boundary: true,
            kind: Link::custom(label),
            ..Self::clamping()
        }
    }

    /// The composed policies, nearest first: this value's own kind, then
    /// each parent's. Flutter's `parent` chain.
    #[must_use]
    pub fn chain(&self) -> Vec<ScrollPhysicsKind> {
        std::iter::once(self.kind)
            .chain(self.ancestors.links())
            .map(Link::kind)
            .collect()
    }

    /// This value's own policy, the first entry of [`chain`](Self::chain).
    #[must_use]
    pub fn kind(&self) -> ScrollPhysicsKind {
        self.kind.kind()
    }

    #[must_use]
    pub const fn always_scrollable(mut self) -> Self {
        self.scrollability = Scrollability::Always;
        self.inherited_never_scrollability = false;
        self.kind = Link::AlwaysScrollable;
        self
    }

    #[must_use]
    pub const fn never_scrollable(mut self) -> Self {
        self.scrollability = Scrollability::Never;
        self.inherited_never_scrollability = false;
        self.kind = Link::NeverScrollable;
        self
    }

    /// Flutter `BouncingScrollPhysics()` with the default
    /// [`ScrollDecelerationRate::Normal`].
    #[must_use]
    pub const fn bouncing(mut self) -> Self {
        self.boundary = BoundaryPhysics::Bouncing {
            deceleration_rate: ScrollDecelerationRate::Normal,
        };
        self.inherited_bounce = None;
        self.inherit_boundary = false;
        self.kind = Link::Bouncing(ScrollDecelerationRate::Normal);
        self
    }

    /// Flutter `BouncingScrollPhysics(decelerationRate: ...)`.
    #[must_use]
    pub const fn bouncing_with(mut self, deceleration_rate: ScrollDecelerationRate) -> Self {
        self.boundary = BoundaryPhysics::Bouncing { deceleration_rate };
        self.inherited_bounce = None;
        self.inherit_boundary = false;
        self.kind = Link::Bouncing(deceleration_rate);
        self
    }

    /// Resolves a scrollability wrapper against the host scroll behavior.
    /// Explicit policies keep their boundary and release choices, but
    /// can still inherit the view's deferred-loading recommendation.
    #[doc(hidden)]
    #[must_use]
    pub fn resolve_with_ambient(mut self, ambient: impl FnOnce() -> Self) -> Self {
        if self.inherit_boundary {
            let ambient = ambient();
            self.inherit_scrollability(ambient);
            let inherits_release = self.boundary == BoundaryPhysics::Clamping;
            self.inherit_custom_hooks(ambient, inherits_release);
            self.inherit_page_policy(ambient, inherits_release);
            // Directly replacing the public boundary with bouncing is
            // also an explicit override.
            if self.boundary == BoundaryPhysics::Clamping {
                self.boundary = ambient.boundary;
                self.inherited_bounce = ambient.inherited_bounce;
            }
            self.maintain_range |= ambient.maintain_range;
            self.inherit_boundary = false;
        } else if self.deferred_loading_heuristic.is_none() {
            self.deferred_loading_heuristic = ambient().deferred_loading_heuristic;
        }
        self
    }

    /// Sets the device pixel ratio that scales [`tolerance`](Self::tolerance).
    /// Non-finite and non-positive ratios keep the previous value.
    #[must_use]
    pub const fn with_device_pixel_ratio(mut self, device_pixel_ratio: f32) -> Self {
        if device_pixel_ratio.is_finite() && device_pixel_ratio > 0. {
            self.device_pixel_ratio = device_pixel_ratio;
        }
        self
    }

    /// Device pixel ratio used for this position's physical tolerances.
    #[must_use]
    pub const fn device_pixel_ratio(self) -> f32 {
        self.device_pixel_ratio
    }

    /// Flutter `ScrollPhysics.toleranceFor`: velocity `1 / (0.050 * dpr)` and
    /// distance `1 / dpr`.
    #[must_use]
    pub fn tolerance(&self) -> ScrollTolerance {
        ScrollTolerance::for_device_pixel_ratio(self.device_pixel_ratio)
    }

    /// Flutter `BouncingScrollPhysics.decelerationRate`; clamping physics
    /// report [`ScrollDecelerationRate::Normal`].
    #[must_use]
    pub const fn deceleration_rate(&self) -> ScrollDecelerationRate {
        match self.boundary {
            BoundaryPhysics::Bouncing { deceleration_rate } => deceleration_rate,
            BoundaryPhysics::Clamping => ScrollDecelerationRate::Normal,
        }
    }

    const fn bounce_input_rate(self) -> Option<ScrollDecelerationRate> {
        match self.boundary {
            BoundaryPhysics::Bouncing { deceleration_rate } => Some(deceleration_rate),
            BoundaryPhysics::Clamping => self.inherited_bounce,
        }
    }

    /// Flutter `ScrollPhysics.spring`: mass 0.5, stiffness 100, damping
    /// ratio 1.1, or mass 0.3, stiffness 75, ratio 1.3 for fast bouncing.
    #[must_use]
    pub fn spring(&self) -> ScrollSpring {
        match self.bounce_input_rate() {
            Some(ScrollDecelerationRate::Fast) => ScrollSpring::with_damping_ratio(0.3, 75., 1.3),
            _ => ScrollSpring::with_damping_ratio(0.5, 100., 1.1),
        }
    }

    /// Flutter's rubber-band spring for a stationary release outside the
    /// scroll extents. Its visible decay has a 70 ms half-life; a second
    /// much faster root makes the system continuous at the release instant.
    #[must_use]
    pub const fn rubber_band_spring() -> ScrollSpring {
        const LAMBDA: f64 = std::f64::consts::LN_2 / 0.07;
        ScrollSpring {
            mass: 1.,
            stiffness: (100_000. * LAMBDA * LAMBDA) as f32,
            damping: (100_001. * LAMBDA) as f32,
        }
    }

    #[must_use]
    pub const fn page_snapping(mut self, extent: f32) -> Self {
        self.snap = SnapPhysics::Page { extent };
        self.snap_is_inherited = false;
        self.kind = Link::Page;
        self
    }

    /// Enables viewport-sized page snapping.  This is the composable
    /// equivalent of Flutter's `PageScrollPhysics` when the page extent is
    /// supplied by the viewport rather than a fixed constructor argument.
    #[must_use]
    pub const fn page(mut self) -> Self {
        self.snap = SnapPhysics::PageViewport;
        self.snap_is_inherited = false;
        self.kind = Link::Page;
        self
    }

    /// Enables PageView snapping for pages occupying a fraction of the viewport.
    #[must_use]
    pub const fn with_page_viewport_fraction(self, fraction: f32) -> Self {
        self.page().with_page_geometry(fraction)
    }

    /// Geometry of a PageView position, independent of whether it snaps.
    #[doc(hidden)]
    #[must_use]
    pub const fn with_page_geometry(mut self, fraction: f32) -> Self {
        self.page_geometry_fraction = Some(if fraction.is_finite() && fraction > 0. {
            fraction
        } else {
            1.
        });
        self
    }

    #[doc(hidden)]
    #[must_use]
    pub const fn page_geometry_fraction(self) -> Option<f32> {
        self.page_geometry_fraction
    }

    fn page_viewport_fraction(self) -> f32 {
        self.page_geometry_fraction.unwrap_or(1.)
    }

    /// Flutter `ScrollPhysics.allowUserScrolling`: this policy's local user
    /// scrolling switch. Use [`Self::should_accept_user_offset`] to include
    /// ancestor policies and the actual position's extents.
    #[must_use]
    pub const fn allows_user_scrolling(self) -> bool {
        self.inherited_never_scrollability || !matches!(self.scrollability, Scrollability::Never)
    }

    fn inherit_scrollability(&mut self, parent: Self) {
        if self.scrollability == Scrollability::WhenScrollable {
            self.scrollability = parent.scrollability;
            self.inherited_never_scrollability = parent.scrollability == Scrollability::Never;
        }
    }

    /// Flutter `ScrollPhysics.shouldAcceptUserOffset`: whether user
    /// input can move this position, independently of controller commands.
    #[must_use]
    pub fn should_accept_user_offset(self, pixels: f32, min: f32, max: f32) -> bool {
        match self.scrollability {
            Scrollability::Never => false,
            Scrollability::Always => true,
            Scrollability::WhenScrollable => pixels != 0. || min != max,
        }
    }

    /// Flutter `ScrollPhysics.shouldUpdate`: whether replacing `previous`
    /// with this policy recreates the scroll position. True when the
    /// [`chain`](Self::chain) changes kind or length anywhere, when a
    /// bouncing policy changes its deceleration rate, or when a custom
    /// release or deferred-loading hook changes (in Flutter, a different
    /// subclass). Other parameters, such as the device pixel ratio or a
    /// page fraction, reconfigure the retained position in place.
    #[must_use]
    pub fn should_update(&self, previous: &Self) -> bool {
        self.kind != previous.kind
            || self.ancestors != previous.ancestors
            || self.ballistic_factory != previous.ballistic_factory
            || self.deferred_loading_heuristic != previous.deferred_loading_heuristic
    }

    /// Whether selection may start edge scrolling. Snapping page physics
    /// prohibit it independently of ordinary gestures and explicit commands.
    /// Callers also need to check whether the position accepts user offsets.
    #[must_use]
    pub const fn allows_selection_edge_scrolling(self) -> bool {
        !self.inherited_page_edge_block && !self.has_page_snap()
    }

    const fn has_page_snap(self) -> bool {
        matches!(
            self.snap,
            SnapPhysics::PageViewport | SnapPhysics::Page { .. }
        )
    }

    fn inherit_page_policy(&mut self, parent: Self, defers_release: bool) {
        if self.has_page_snap() {
            // The local snap already supplies the edge restriction.
            return;
        }
        if defers_release && self.snap == SnapPhysics::None && parent.has_page_snap() {
            self.snap = parent.snap;
            self.snap_is_inherited = true;
        } else {
            self.inherited_page_edge_block |= !parent.allows_selection_edge_scrolling();
        }
    }

    /// Whether a reveal request from a descendant may move this viewport.
    /// It does not constrain explicit scroll commands.
    #[must_use]
    pub const fn allows_implicit_scrolling(self) -> bool {
        if let Some(allow) = self.implicit_scrolling {
            return allow;
        }
        self.page_geometry_fraction.is_none()
            && (self.snap_is_inherited || !self.has_page_snap())
            && self.allows_user_scrolling()
    }

    #[doc(hidden)]
    #[must_use]
    pub const fn with_implicit_scrolling(mut self, allow: bool) -> Self {
        self.implicit_scrolling = Some(allow);
        self
    }

    #[must_use]
    pub const fn fixed_extent_snapping(mut self, extent: f32) -> Self {
        self.snap = SnapPhysics::FixedExtent { extent };
        self.snap_is_inherited = false;
        self.kind = Link::FixedExtent;
        self
    }

    /// The configured bouncing resistance at a fractional overscroll extent.
    /// A resting mobile scroll begins at 0.52; fast physics begin at 0.26.
    #[must_use]
    pub fn friction_factor(&self, overscroll_fraction: f32) -> f32 {
        self.bounce_input_rate()
            .unwrap_or(ScrollDecelerationRate::Normal)
            .friction_factor(overscroll_fraction)
    }

    /// Resists a user drag delta in finger coordinates before applying it to
    /// the position. An in-range position passes through the delta. A
    /// clamping policy can inherit out-of-range friction from its parent.
    #[must_use]
    pub fn apply_physics_to_user_offset(&self, metrics: crate::ScrollMetrics, offset: f32) -> f32 {
        match self.bounce_input_rate() {
            Some(deceleration_rate) if offset != 0. && metrics.out_of_range() => {
                bouncing_finger_offset(
                    deceleration_rate,
                    metrics.pixels,
                    offset,
                    metrics.min_scroll_extent,
                    metrics.max_scroll_extent,
                    metrics.viewport_dimension,
                )
            }
            _ => offset,
        }
    }

    /// Returns the signed portion of a proposed movement rejected by the
    /// bounds. A clamping position already past an edge can move inward
    /// gradually; only motion farther outside is blocked. Bouncing rejects
    /// nothing.
    ///
    /// # Errors
    ///
    /// Clamping reports a redundant request when the proposed position equals
    /// the current pixels, with the original physics and metrics preserved.
    pub fn apply_boundary_conditions(
        &self,
        metrics: crate::ScrollMetrics,
        proposed_position: f32,
    ) -> Result<f32, RedundantBoundaryRequest> {
        if self.boundary != BoundaryPhysics::Clamping {
            return Ok(0.);
        }
        let pixels = metrics.pixels;
        let min = metrics.min_scroll_extent;
        let max = metrics.max_scroll_extent;
        if proposed_position == pixels {
            return Err(RedundantBoundaryRequest {
                physics: *self,
                metrics,
                proposed_position,
            });
        }
        let accepted = clamping_position(pixels, min, max, proposed_position);
        Ok(if accepted == proposed_position {
            0.
        } else {
            proposed_position - accepted
        })
    }

    /// Applies a raw logical delta. Bounds are normalized, non-finite input is
    /// rejected, and clamping returns exactly the unused portion for nesting.
    #[must_use]
    pub fn apply_delta(self, current: f32, delta: f32, min: f32, max: f32) -> ScrollDelta {
        self.apply_delta_in_viewport(current, delta, min, max, 0.)
    }

    /// [`apply_delta`](Self::apply_delta) for a viewport of known main-axis
    /// size. Bouncing physics scale the resistance to overscroll by the
    /// fraction of the viewport already scrolled past the edge, as Flutter's
    /// `BouncingScrollPhysics.applyPhysicsToUserOffset` does; a zero viewport
    /// counts as no overscroll fraction.
    #[must_use]
    pub fn apply_delta_in_viewport(
        self,
        current: f32,
        delta: f32,
        min: f32,
        max: f32,
        viewport: f32,
    ) -> ScrollDelta {
        if !current.is_finite() || !delta.is_finite() {
            return ScrollDelta {
                position: current,
                unconsumed: delta,
                ..ScrollDelta::default()
            };
        }
        if self.scrollability == Scrollability::Never {
            return ScrollDelta {
                position: current,
                unconsumed: delta,
                ..ScrollDelta::default()
            };
        }
        let (min, max) = (min.min(max), max.max(min));
        if min == max && self.scrollability == Scrollability::WhenScrollable {
            return ScrollDelta {
                position: current.clamp(min, max),
                unconsumed: delta,
                ..ScrollDelta::default()
            };
        }
        match (self.boundary, self.inherited_bounce) {
            (BoundaryPhysics::Clamping, Some(rate)) => {
                let applied = bouncing_user_offset(rate, current, delta, min, max, viewport);
                let proposed = current + applied;
                let position = clamping_position(current, min, max, proposed);
                let consumed = position - current;
                let rejected = if position == proposed {
                    0.
                } else {
                    applied - consumed
                };
                ScrollDelta {
                    position,
                    consumed,
                    unconsumed: rejected,
                    overscroll: rejected,
                    accepted: consumed != 0. || self.scrollability == Scrollability::Always,
                }
            }
            (BoundaryPhysics::Clamping, None) => {
                let position = (current + delta).clamp(min, max);
                let consumed = position - current;
                ScrollDelta {
                    position,
                    consumed,
                    unconsumed: delta - consumed,
                    // `ClampingScrollPhysics.applyBoundaryConditions`: the
                    // part past an edge is reported as overscroll.
                    overscroll: delta - consumed,
                    accepted: consumed != 0. || self.scrollability == Scrollability::Always,
                }
            }
            (BoundaryPhysics::Bouncing { deceleration_rate }, _) => {
                let applied =
                    bouncing_user_offset(deceleration_rate, current, delta, min, max, viewport);
                let position = current + applied;
                let consumed = position - current;
                ScrollDelta {
                    position,
                    consumed,
                    // `applyBoundaryConditions` is 0 for bouncing physics:
                    // the position owns the whole sequence, so nothing is
                    // returned to a parent.
                    unconsumed: 0.,
                    overscroll: if position < min {
                        position - min
                    } else {
                        (position - max).max(0.)
                    },
                    accepted: true,
                }
            }
        }
    }

    /// Selects the deterministic page/fixed-item settle target from current
    /// position and velocity. Pages follow Flutter's `PageScrollPhysics`: a
    /// velocity beyond the tolerance velocity (20 px/s) moves half a page in
    /// its direction, then the page rounds to the nearest whole page. Fixed
    /// extents keep the fling-strength rule (above 120 px/s rounds away from
    /// rest, below -120 rounds back; slower movement picks the nearest item).
    #[must_use]
    pub fn snap_target(self, position: f32, velocity: f32, min: f32, max: f32) -> f32 {
        self.snap_target_for_extent(position, velocity, min, max, 0.)
    }

    /// Selects a snap target, resolving [`SnapPhysics::PageViewport`] against
    /// the supplied viewport extent.
    #[must_use]
    pub fn snap_target_for_extent(
        self,
        position: f32,
        velocity: f32,
        min: f32,
        max: f32,
        viewport_extent: f32,
    ) -> f32 {
        let extent = match self.snap {
            SnapPhysics::None => return position.clamp(min.min(max), max.max(min)),
            SnapPhysics::Page { extent } | SnapPhysics::FixedExtent { extent } => extent,
            SnapPhysics::PageViewport => viewport_extent * self.page_viewport_fraction(),
        };
        if !extent.is_finite() || extent <= 0. {
            return position.clamp(min.min(max), max.max(min));
        }
        let page_origin = match self.snap {
            SnapPhysics::PageViewport => {
                crate::pixels_for_page(0., viewport_extent, self.page_viewport_fraction())
            }
            _ => 0.,
        };
        let unit = (position - page_origin) / extent;
        let index = match self.snap {
            // Flutter `PageScrollPhysics._getTargetPixels` (page_view.dart:590).
            SnapPhysics::Page { .. } | SnapPhysics::PageViewport => {
                let tolerance_velocity = self.tolerance().velocity;
                let page = if velocity < -tolerance_velocity {
                    unit - 0.5
                } else if velocity > tolerance_velocity {
                    unit + 0.5
                } else {
                    unit
                };
                page.round()
            }
            // Flutter `FixedExtentScrollPhysics`: settle on the item nearest
            // to where the underlying ballistic simulation would naturally
            // stop (`_getItemFromOffset` over `x(double.infinity)`).
            SnapPhysics::FixedExtent { .. } | SnapPhysics::None => {
                let natural = self
                    .ballistic_simulation(position, velocity, min, max)
                    .map_or(position, |simulation| simulation.final_x());
                (natural.clamp(min.min(max), max.max(min)) / extent).round()
            }
        };
        (page_origin + index * extent).clamp(min.min(max), max.max(min))
    }

    /// Returns the page/fixed-item step used for semantic scroll actions.
    /// Viewport pages resolve against the current viewport dimension.
    #[must_use]
    pub fn snap_extent(self, viewport_extent: f32) -> Option<f32> {
        let extent = match self.snap {
            SnapPhysics::Page { extent } | SnapPhysics::FixedExtent { extent } => extent,
            SnapPhysics::PageViewport => viewport_extent * self.page_viewport_fraction(),
            SnapPhysics::None => return None,
        };
        (extent.is_finite() && extent > 0.).then_some(extent)
    }

    /// Advances a bounce spring by `elapsed_seconds`, the monotonic time since
    /// the spring started from `position` with `velocity`. This evaluates
    /// Flutter's closed-form `ScrollSpringSimulation` toward the nearest
    /// content bound, so the result never depends on how frames partition the
    /// motion. Runtime schedulers own when to call this.
    #[must_use]
    pub fn spring_step(
        self,
        position: f32,
        velocity: f32,
        elapsed_seconds: f32,
        min: f32,
        max: f32,
    ) -> ScrollSpringStep {
        let (low, high) = (min.min(max), max.max(min));
        let target = position.clamp(low, high);
        if !matches!(self.boundary, BoundaryPhysics::Bouncing { .. }) {
            return ScrollSpringStep {
                position: target,
                velocity: 0.,
                settled: true,
            };
        }
        let simulation = FlingSimulation::scroll_spring(
            self.spring(),
            position,
            target,
            velocity,
            self.tolerance(),
        );
        let elapsed = if elapsed_seconds.is_finite() {
            elapsed_seconds.max(0.)
        } else {
            0.
        };
        let settled = simulation.is_done(elapsed);
        ScrollSpringStep {
            position: if settled {
                target
            } else {
                simulation.x(elapsed)
            },
            velocity: if settled { 0. } else { simulation.dx(elapsed) },
            settled,
        }
    }

    fn inherit_custom_hooks(&mut self, parent: Self, inherits_release: bool) {
        // A transparent wrapper delegates release to its parent. A page
        // policy delegates only at an outward edge; a local factory still
        // owns the whole release, including the in-range case.
        if inherits_release
            && self.ballistic_factory.is_none()
            && (self.snap == SnapPhysics::None || self.has_page_snap())
            && let Some(factory) = parent.ballistic_factory
        {
            self.ballistic_factory = Some(factory);
            self.ballistic_factory_at_page_edge_only =
                self.has_page_snap() || parent.ballistic_factory_at_page_edge_only;
        }
        // The stock physics families do not override this recommendation.
        self.deferred_loading_heuristic = self
            .deferred_loading_heuristic
            .or(parent.deferred_loading_heuristic);
    }

    /// Composes this policy with an ancestor. Explicit clamping still owns
    /// boundaries and ballistics, but inherits input behavior from a
    /// bouncing ancestor. An explicit boundary policy also owns release
    /// over a page ancestor, but still inherits its selection-edge gate.
    /// Scrollability-only wrappers inherit the ancestor's release, including
    /// a custom factory. An ancestor's deferred-loading heuristic is used
    /// when this policy does not supply one.
    #[must_use]
    pub fn apply_to(mut self, parent: Self) -> Self {
        self.ancestors = self.ancestors.concat(parent.kind, parent.ancestors);
        self.inherit_scrollability(parent);
        let inherits_release = self.inherit_boundary && self.boundary == BoundaryPhysics::Clamping;
        self.inherit_custom_hooks(parent, inherits_release);
        self.inherit_page_policy(parent, inherits_release);
        if inherits_release {
            self.boundary = parent.boundary;
        }
        if self.boundary == BoundaryPhysics::Clamping {
            self.inherited_bounce = self.inherited_bounce.or(parent.bounce_input_rate());
        }
        // A scrollability-only wrapper defers its boundary to an explicit
        // parent before considering the viewport's ambient scroll behavior.
        // Keep inheriting when both policies are transparent wrappers.
        self.inherit_boundary = self.inherit_boundary
            && parent.inherit_boundary
            && self.boundary == BoundaryPhysics::Clamping;
        if self.snap == SnapPhysics::None && matches!(parent.snap, SnapPhysics::FixedExtent { .. })
        {
            self.snap = parent.snap;
        }
        self.maintain_range |= parent.maintain_range;
        self
    }

    /// Sets the ancestor for this policy. See [`Self::apply_to`].
    #[must_use]
    pub fn parent(self, parent: Self) -> Self {
        self.apply_to(parent)
    }

    #[must_use]
    pub fn then(self, next: Self) -> Self {
        next.apply_to(self)
    }

    #[must_use]
    pub const fn range_maintaining(mut self) -> Self {
        self.maintain_range = true;
        self
    }

    /// Whether this policy keeps a trailing-edge position when extents
    /// change.
    #[must_use]
    pub const fn is_range_maintaining(self) -> bool {
        self.maintain_range
    }

    #[must_use]
    pub const fn carousel(mut self, item_extent: f32) -> Self {
        self.snap = SnapPhysics::FixedExtent {
            extent: item_extent,
        };
        self.kind = Link::FixedExtent;
        self
    }

    /// Flutter `ScrollPhysics.minFlingVelocity`: `kMinFlingVelocity` (50
    /// px/s), doubled by `BouncingScrollPhysics` to require a more deliberate
    /// fling.
    #[must_use]
    pub const fn min_fling_velocity(&self) -> f32 {
        if self.bounce_input_rate().is_some() {
            MIN_FLING_VELOCITY * 2.
        } else {
            MIN_FLING_VELOCITY
        }
    }

    /// Flutter `ScrollPhysics.maxFlingVelocity`: `kMaxFlingVelocity`, eight
    /// times that for fast bouncing physics.
    #[must_use]
    pub const fn max_fling_velocity(&self) -> f32 {
        match self.bounce_input_rate() {
            Some(ScrollDecelerationRate::Fast) => MAX_FLING_VELOCITY * 8.,
            _ => MAX_FLING_VELOCITY,
        }
    }

    /// Flutter `ScrollPhysics.recommendDeferredLoading`: whether a scroll
    /// moving at `velocity` (logical pixels per second) is fast enough that
    /// expensive work, such as resolving images, should wait. Flutter's root
    /// physics compare the speed with the longest side of the view in
    /// physical pixels, `physical_longest_side`. This scalar method is
    /// the default rule; the controller also honors custom heuristics
    /// that inspect its position metrics.
    #[must_use]
    pub fn recommend_deferred_loading(&self, velocity: f32, physical_longest_side: f32) -> bool {
        velocity.abs() > physical_longest_side
    }

    /// Overrides the recommendation used by builders inside this viewport.
    #[must_use]
    pub const fn with_deferred_loading_heuristic(
        mut self,
        heuristic: ScrollDeferredLoadingHeuristic,
    ) -> Self {
        self.deferred_loading_heuristic = Some(DeferredLoadingHeuristic(heuristic));
        self
    }

    pub(crate) fn recommend_deferred_loading_at(
        &self,
        velocity: f32,
        physical_longest_side: f32,
        metrics: impl FnOnce() -> crate::ScrollMetrics,
    ) -> bool {
        match self.deferred_loading_heuristic {
            Some(heuristic) => (heuristic.0)(velocity, metrics(), physical_longest_side),
            None => self.recommend_deferred_loading(velocity, physical_longest_side),
        }
    }

    /// Flutter `ScrollPhysics.minFlingDistance`: `kTouchSlop`.
    #[must_use]
    pub const fn min_fling_distance(&self) -> f32 {
        TOUCH_SLOP
    }

    /// Flutter `BouncingScrollPhysics.carriedMomentum`: how much of the
    /// velocity of a fling that was held is added to the next fling in the
    /// same direction. Clamping without a bouncing parent carries nothing.
    #[must_use]
    pub fn carried_momentum(&self, existing_velocity: f32) -> f32 {
        match self.bounce_input_rate() {
            Some(_) if existing_velocity.is_finite() => {
                existing_velocity.signum()
                    * (0.000_816 * existing_velocity.abs().powf(1.967)).min(40_000.)
            }
            _ => 0.,
        }
    }

    /// Overrides the default release simulation with a metrics-aware
    /// factory. Returning `None` settles immediately instead of falling
    /// back to the boundary policy's default simulation.
    #[must_use]
    pub const fn with_ballistic_factory(mut self, factory: ScrollBallisticFactory) -> Self {
        self.ballistic_factory = Some(BallisticFactory(factory));
        self.ballistic_factory_at_page_edge_only = false;
        self
    }

    #[doc(hidden)]
    #[must_use]
    pub const fn has_ballistic_factory(&self) -> bool {
        self.ballistic_factory.is_some()
    }

    pub(crate) fn inherit_ballistic_factory(&mut self, from: Self) {
        self.ballistic_factory = from.ballistic_factory;
        self.ballistic_factory_at_page_edge_only = from.ballistic_factory_at_page_edge_only;
    }

    /// Creates a ballistic from the full position snapshot, including a
    /// caller's factory when supplied. Nested views pass combined metrics.
    #[must_use]
    pub fn ballistic_for_metrics(
        &self,
        metrics: crate::ScrollMetrics,
        velocity: f32,
    ) -> Option<FlingSimulation> {
        if let Some(factory) = self.ballistic_factory {
            return (factory.0)(metrics, velocity);
        }
        self.with_device_pixel_ratio(metrics.device_pixel_ratio)
            .ballistic_simulation(
                metrics.pixels,
                velocity,
                metrics.min_scroll_extent,
                metrics.max_scroll_extent,
            )
    }

    /// Resolves a release from the position snapshot. Viewport-sized pages
    /// use the live position fraction when supplied, falling back to the
    /// configured fraction for ordinary metrics. A custom factory receives
    /// the original snapshot unchanged.
    #[must_use]
    pub fn release_for_metrics(
        &self,
        metrics: crate::ScrollMetrics,
        velocity: f32,
    ) -> Option<FlingSimulation> {
        if let Some(factory) = self.ballistic_factory
            && (!self.ballistic_factory_at_page_edge_only
                || !self.has_page_snap()
                || points_outward_at_extent(
                    metrics.pixels,
                    velocity,
                    metrics.min_scroll_extent.min(metrics.max_scroll_extent),
                    metrics.max_scroll_extent.max(metrics.min_scroll_extent),
                ))
        {
            return (factory.0)(metrics, velocity);
        }
        let mut physics = self.with_device_pixel_ratio(metrics.device_pixel_ratio);
        if let SnapPhysics::PageViewport = physics.snap
            && let Some(fraction) = metrics.page_viewport_fraction
            && fraction.is_finite()
            && fraction > 0.
        {
            physics = physics.with_page_geometry(fraction);
        }
        physics.release_simulation(
            metrics.pixels,
            velocity,
            metrics.min_scroll_extent,
            metrics.max_scroll_extent,
            metrics.viewport_dimension,
        )
    }

    /// Flutter `ScrollPhysics.createBallisticSimulation` for a scroll at
    /// `position` inside `[min, max]` released with `velocity`, or `None`
    /// when the scroll goes idle.
    ///
    /// Bouncing physics run a `BouncingScrollSimulation` whenever the speed
    /// reaches the tolerance velocity or the position is beyond an extent:
    /// friction inside the extents and a spring at the one it crosses.
    /// Clamping physics spring back from beyond an extent, otherwise run a
    /// `ClampingScrollSimulation` unless the fling pushes into the extent
    /// the position already rests on.
    #[must_use]
    pub fn ballistic_simulation(
        &self,
        position: f32,
        velocity: f32,
        min: f32,
        max: f32,
    ) -> Option<FlingSimulation> {
        if !position.is_finite() || !velocity.is_finite() {
            return None;
        }
        let (leading, trailing) = (min.min(max), max.max(min));
        let tolerance = self.tolerance();
        match self.boundary {
            BoundaryPhysics::Bouncing { deceleration_rate } => {
                let out_of_range = position < leading || position > trailing;
                let stationary = velocity.abs() < tolerance.velocity;
                (!stationary || out_of_range).then(|| {
                    let spring = if stationary && out_of_range {
                        Self::rubber_band_spring()
                    } else {
                        self.spring()
                    };
                    FlingSimulation::bouncing(
                        spring,
                        position,
                        velocity,
                        leading,
                        trailing,
                        match deceleration_rate {
                            ScrollDecelerationRate::Fast => 1400.,
                            ScrollDecelerationRate::Normal => 0.,
                        },
                        tolerance,
                    )
                })
            }
            BoundaryPhysics::Clamping => {
                if position > trailing || position < leading {
                    let end = if position > trailing {
                        trailing
                    } else {
                        leading
                    };
                    return Some(FlingSimulation::scroll_spring(
                        self.spring(),
                        position,
                        end,
                        velocity.min(0.),
                        tolerance,
                    ));
                }
                if velocity.abs() < tolerance.velocity
                    || (velocity > 0. && position >= trailing)
                    || (velocity < 0. && position <= leading)
                {
                    return None;
                }
                Some(FlingSimulation::clamping(position, velocity))
            }
        }
    }

    /// Flutter `PageScrollPhysics.createBallisticSimulation`: a spring onto the
    /// page the release settles on (half a page further in the fling's
    /// direction past the tolerance velocity, then rounded), or the parent
    /// ballistics when out of range and not headed back in.
    #[must_use]
    pub fn page_ballistic_simulation(
        &self,
        position: f32,
        velocity: f32,
        min: f32,
        max: f32,
        page_extent: f32,
    ) -> Option<FlingSimulation> {
        if !(page_extent.is_finite() && page_extent > 0.) || !position.is_finite() {
            return self.ballistic_simulation(position, velocity, min, max);
        }
        let (leading, trailing) = (min.min(max), max.max(min));
        if points_outward_at_extent(position, velocity, leading, trailing) {
            return self.ballistic_simulation(position, velocity, min, max);
        }
        // A live PageView reads its current page from the bounded position,
        // while the spring itself still starts at the actual overscroll.
        let page_pixels =
            if self.snap == SnapPhysics::PageViewport && self.page_geometry_fraction.is_some() {
                position.clamp(leading, trailing)
            } else {
                position
            };
        let target =
            self.snap_target_for_extent(page_pixels, velocity, leading, trailing, page_extent);
        (target != position).then(|| {
            FlingSimulation::scroll_spring(
                self.spring(),
                position,
                target,
                velocity,
                self.tolerance(),
            )
        })
    }

    /// The simulation a released drag runs, honoring the snap policy: pages
    /// and fixed extents settle on an item, anything else runs the ordinary
    /// [`ballistic_simulation`](Self::ballistic_simulation). `viewport` is the
    /// main-axis viewport size that [`SnapPhysics::PageViewport`] resolves
    /// against.
    #[must_use]
    pub fn release_simulation(
        &self,
        position: f32,
        velocity: f32,
        min: f32,
        max: f32,
        viewport: f32,
    ) -> Option<FlingSimulation> {
        match self.snap {
            SnapPhysics::None => self.ballistic_simulation(position, velocity, min, max),
            SnapPhysics::Page { extent } => {
                self.page_ballistic_simulation(position, velocity, min, max, extent)
            }
            SnapPhysics::PageViewport => {
                self.page_ballistic_simulation(position, velocity, min, max, viewport)
            }
            SnapPhysics::FixedExtent { extent } => {
                self.fixed_extent_ballistic_simulation(position, velocity, min, max, extent)
            }
        }
    }

    /// Flutter `FixedExtentScrollPhysics.createBallisticSimulation`: settle
    /// on the item nearest to where the underlying simulation would stop.
    #[must_use]
    pub fn fixed_extent_ballistic_simulation(
        &self,
        position: f32,
        velocity: f32,
        min: f32,
        max: f32,
        item_extent: f32,
    ) -> Option<FlingSimulation> {
        let parent = self.ballistic_simulation(position, velocity, min, max);
        if !(item_extent.is_finite() && item_extent > 0.) || !position.is_finite() {
            return parent;
        }
        let (leading, trailing) = (min.min(max), max.max(min));
        // Out of range and not headed back in: the parent ballistics put the
        // position back at the boundary.
        if (velocity <= 0. && position <= leading) || (velocity >= 0. && position >= trailing) {
            return parent;
        }
        // It would have ended at a scroll extent anyway.
        if let Some(natural) = &parent {
            let final_x = natural.final_x();
            if final_x == leading || final_x == trailing {
                return parent;
            }
        }
        let natural = parent.as_ref().map_or(position, FlingSimulation::final_x);
        let settling_item = (natural.clamp(leading, trailing) / item_extent).round();
        let settling_pixels = settling_item * item_extent;
        let tolerance = self.tolerance();
        // Already at rest where it intends to land.
        if velocity.abs() < tolerance.velocity
            && (settling_pixels - position).abs() < tolerance.distance
        {
            return None;
        }
        // Too slow to break past the current item: spring back onto it.
        let current_item = (position.clamp(leading, trailing) / item_extent).round();
        if settling_item == current_item {
            return Some(FlingSimulation::spring(
                self.spring(),
                position,
                settling_pixels,
                velocity,
                tolerance,
            ));
        }
        // A friction whose drag is tuned to land exactly on the item.
        Some(FlingSimulation::friction_through(
            position,
            settling_pixels,
            velocity,
            tolerance.velocity * velocity.signum(),
        ))
    }

    /// Flutter's ballistic simulation for a position that is not near an
    /// extent: [`ballistic_simulation`](Self::ballistic_simulation) over
    /// unbounded extents.
    #[must_use]
    pub fn fling_simulation(&self, position: f32, velocity: f32) -> Option<FlingSimulation> {
        self.ballistic_simulation(position, velocity, f32::NEG_INFINITY, f32::INFINITY)
    }

    /// Flutter `ScrollPhysics.dragStartDistanceMotionThreshold`: the distance a
    /// drag must travel from rest before it moves the content. Only
    /// `BouncingScrollPhysics` has one (3.5, `scroll_physics.dart:788`);
    /// clamping physics inherit it when the parent is bouncing.
    #[must_use]
    pub const fn drag_start_distance_motion_threshold(&self) -> Option<f32> {
        if self.bounce_input_rate().is_some() {
            Some(3.5)
        } else {
            None
        }
    }
}

pub(crate) fn clamping_position(pixels: f32, min: f32, max: f32, proposed: f32) -> f32 {
    if (proposed < pixels && pixels <= min) || (max <= pixels && pixels < proposed) {
        pixels
    } else if proposed < min && min < pixels {
        min
    } else if pixels < max && max < proposed {
        max
    } else {
        proposed
    }
}

impl ScrollController {
    /// Applies one unified scroll policy step. Clamping is persisted normally;
    /// transient bounce positions stay in memory and return through
    /// [`ScrollPhysics::spring_step`] rather than being restored as a logical
    /// position.
    pub fn apply_physics(&self, physics: ScrollPhysics, delta: f32) -> ScrollDelta {
        self.changes.track();
        let previous = {
            let state = self.state.borrow();
            if state.fixed_viewport_offset {
                return ScrollDelta {
                    position: state.offset,
                    unconsumed: delta,
                    ..ScrollDelta::default()
                };
            }
            state.offset
        };
        let result = physics.apply_delta_in_viewport(
            previous,
            delta,
            self.min_offset(),
            self.max_offset(),
            self.viewport_extent(),
        );
        // Flutter reports `OverscrollNotification` only for the amount the
        // boundary conditions clamp away (`ScrollPosition.setPixels`).
        // Bouncing physics return no boundary overscroll: the position
        // itself carries the bounce.
        let reports_overscroll =
            result.overscroll != 0. && matches!(physics.boundary, BoundaryPhysics::Clamping);
        if result.position == previous {
            if reports_overscroll {
                self.dispatch_notification(
                    ScrollNotificationType::Overscroll,
                    0.,
                    result.overscroll,
                );
            }
            return result;
        }
        let persistence = {
            let mut state = self.state.borrow_mut();
            state.offset = result.position;
            if !(state.min_offset..=state.max_offset).contains(&state.offset) {
                state.activity_drag_blocks_children = false;
            }
            state.pending_restored_offset = None;
            state.revision += 1;
            let in_range = (state.min_offset..=state.max_offset).contains(&result.position);
            (matches!(physics.boundary, BoundaryPhysics::Clamping)
                || (in_range
                    && state
                        .restoration
                        .as_ref()
                        .is_some_and(|binding| binding.viewport)))
            .then(|| (state.restoration_for_motion(), result.position))
        };
        if let Some((restoration, offset)) = persistence {
            persist_scroll_offset(restoration, offset);
        }
        self.dispatch_notification(
            ScrollNotificationType::Update,
            result.position - previous,
            0.,
        );
        if reports_overscroll {
            self.dispatch_notification(
                ScrollNotificationType::Overscroll,
                result.position - previous,
                result.overscroll,
            );
        }
        result
    }

    /// Stores a spring result produced with a monotonic frame duration.
    pub fn apply_spring_step(&self, step: ScrollSpringStep) -> bool {
        let previous = self.offset();
        if !step.position.is_finite() || step.position == previous {
            return false;
        }
        let mut state = self.state.borrow_mut();
        state.offset = step.position;
        state.revision += 1;
        drop(state);
        self.dispatch_notification(ScrollNotificationType::Update, step.position - previous, 0.);
        true
    }
    /// Updates content and viewport extents while no attachment owns the
    /// controller, failing without mutating anything otherwise. This is
    /// the unattached-publication entry: free controllers (headless
    /// models, tests, hosts driving their own position) publish here,
    /// while attached viewports publish through their
    /// [`MetricAttachment`](crate::MetricAttachment). A rejection
    /// preserves extents, offset, revision, ownership, and emits no
    /// notifications — authority is validated before any mutation,
    /// clamping, or dispatch.
    pub fn update_extents(&self, content: f32, viewport: f32) -> Result<(), MetricWriteError> {
        self.update_extents_with_physics(content, viewport, ScrollPhysics::default())
    }

    /// Updates content and viewport extents while applying the configured
    /// range-maintaining policy, subject to the same attachment rule as
    /// [`update_extents`](Self::update_extents): writes only while no
    /// attachment owns the controller.
    ///
    /// A plain extent update clamps a position when the new range becomes
    /// smaller.  [`ScrollPhysics::range_maintaining`] additionally keeps a
    /// position that was anchored to the old trailing edge anchored to the
    /// new trailing edge.  This is the important case for a list whose
    /// content grows, shrinks, or whose viewport is resized while the user is
    /// at the end.  The ordinary `update_extents` API remains available for
    /// callers that want simple clamping.
    pub fn update_extents_with_physics(
        &self,
        content: f32,
        viewport: f32,
        physics: ScrollPhysics,
    ) -> Result<(), MetricWriteError> {
        self.try_publish_viewport_metrics(ViewportMetricsUpdate::new(content, viewport, physics))
    }

    /// Publishes a complete metrics update from an unattached viewport.
    #[doc(hidden)]
    pub fn try_publish_viewport_metrics(
        &self,
        update: ViewportMetricsUpdate,
    ) -> Result<(), MetricWriteError> {
        self.publish_unattached_extents(update, None)
    }

    /// Publishes explicit logical endpoints from a headless viewport.
    #[doc(hidden)]
    pub fn try_publish_viewport_metrics_with_bounds(
        &self,
        update: ViewportMetricsUpdate,
        bounds: crate::ScrollBounds,
    ) -> Result<(), MetricWriteError> {
        self.publish_unattached_extents(update, Some(bounds))
    }

    fn publish_unattached_extents(
        &self,
        update: ViewportMetricsUpdate,
        bounds: Option<crate::ScrollBounds>,
    ) -> Result<(), MetricWriteError> {
        let publication = {
            let mut state = self.state.borrow_mut();
            if let Some(live) = state.metric_attachment {
                return Err(MetricWriteError::attached(live.tree));
            }
            Self::commit_extent_state_with_bounds(&mut state, update, bounds)
        };
        self.finish_extent_publication(publication);
        Ok(())
    }

    /// The single extent-update algorithm behind every publication path:
    /// attached, unattached-checked, and paired. Runs under the caller's
    /// state lock with authority already validated, so all paths share
    /// identical clamping, pending-request, revision, context, and
    /// restoration behavior.
    pub(crate) fn commit_extent_state(
        state: &mut ScrollState,
        update: ViewportMetricsUpdate,
    ) -> ExtentPublication {
        Self::commit_extent_state_with_bounds(state, update, None)
    }

    pub(crate) fn commit_extent_state_with_bounds(
        state: &mut ScrollState,
        update: ViewportMetricsUpdate,
        bounds: Option<crate::ScrollBounds>,
    ) -> ExtentPublication {
        state.externally_published_metrics = state.metric_attachment.is_none();
        // Flutter publishes initial dimensions even when a newly mounted
        // zero-area viewport happens to equal all of our numeric defaults.
        let first_viewport_publication = state
            .metric_attachment
            .as_mut()
            .is_some_and(|owner| !std::mem::replace(&mut owner.viewport_published, true));
        let old_offset = state.offset;
        // An attached viewport correcting its pixels for new dimensions uses
        // Flutter's correctPixels, not a scroll update. Keep the unattached
        // controller's explicit extent-update behavior and deferred jumps.
        let notify_offset_change = state.pending_jump_offset.is_some()
            || (state.metric_attachment.is_none() && update.fixed_item_extent.is_none());
        let old_content = state.content_extent;
        let old_viewport = state.viewport_extent;
        let old_min_offset = state.min_offset;
        let old_max_offset = state.max_offset;
        let reported_start_changed =
            std::mem::replace(&mut state.open_leading_extent, update.open_leading_extent)
                != update.open_leading_extent;
        let reported_end_changed =
            std::mem::replace(&mut state.open_trailing_extent, update.open_trailing_extent)
                != update.open_trailing_extent;
        let leading = if update.leading.is_finite() {
            update.leading.max(0.)
        } else {
            0.
        };
        state.viewport_extent = update.viewport.max(0.);
        if let Some(bounds) = bounds {
            state.min_offset = bounds.min;
            state.max_offset = bounds.max;
            state.content_extent = bounds.max - bounds.min + state.viewport_extent;
        } else {
            state.content_extent = update.content.max(0.);
            state.min_offset = -leading;
            let trailing = update.trailing.unwrap_or(state.content_extent - leading);
            state.max_offset = (trailing - state.viewport_extent).max(0.);
        }
        let page_fraction = update.physics.page_geometry_fraction();
        if let Some(fraction) = page_fraction.filter(|fraction| *fraction > 1.) {
            // PagePosition exposes the centered first and last pages as
            // its bounds, not the edges of the underlying sliver content.
            let inset =
                crate::controller::initial_page_pixel_offset(state.viewport_extent, fraction);
            state.min_offset += inset;
            state.max_offset = (state.max_offset - inset).max(state.min_offset);
        }
        let (min, max) = (state.min_offset, state.max_offset);
        let previous_physics = state.last_physics.replace(update.physics);
        if previous_physics.is_some_and(|previous| update.physics.should_update(&previous))
            && let Some(live) = &mut state.metric_attachment
        {
            live.recreate_position();
        }
        let had_page_geometry = previous_physics
            .and_then(ScrollPhysics::page_geometry_fraction)
            .is_some();
        let explicit_bounds_changed = reported_start_changed
            || reported_end_changed
            || ((bounds.is_some()
                || update.trailing.is_some()
                || page_fraction.is_some()
                || had_page_geometry)
                && (min != old_min_offset || max != old_max_offset));
        if let Some((axis, reverse)) = update.context {
            state.notification_context = Some((axis, reverse));
        }
        let viewport = state.viewport_extent;
        let attachment = state.metric_attachment.map(|owner| owner.id);
        let cached_page = state.cached_zero_page.take();
        let handoff = match update.position_handoff {
            Some(crate::ViewportPositionHandoff::Pixels(offset)) if offset.is_finite() => {
                Some((offset, None))
            }
            Some(crate::ViewportPositionHandoff::Page(page)) if page.is_finite() => page_fraction
                .map(|fraction| {
                    (
                        crate::pixels_for_page(page, viewport, fraction),
                        (viewport == 0.).then_some(page),
                    )
                }),
            _ => None,
        };
        if viewport == 0. && attachment.is_some() && page_fraction.is_some() {
            let startup_page = match state.pending_initial_offset {
                Some(crate::controller::InitialOffset::Page { page, .. }) => Some(page),
                _ => None,
            };
            let old_page = previous_physics
                .and_then(ScrollPhysics::page_geometry_fraction)
                .filter(|_| old_viewport > 0.)
                // Flutter installs the new viewport dimension before it
                // decodes the old pixels. The centering origin for fractions
                // greater than one is therefore zero on collapse, even though
                // the divisor still uses the old width.
                .map(|fraction| {
                    crate::controller::page_for_resized_viewport(
                        old_offset,
                        old_viewport,
                        viewport,
                        fraction,
                    )
                });
            state.cached_zero_page = Some(startup_page.or(old_page).or(cached_page).unwrap_or(0.));
        }
        let fixed_start = if viewport > 0. || handoff.is_some() {
            state
                .fixed_extent_start
                .as_mut()
                .and_then(|start| start.take_position(attachment, update.fixed_item_extent))
        } else {
            None
        };
        // An ordinary attached wheel exposes ScrollController's requested
        // pixel position on its first paint; any out-of-range portion then
        // springs back. A discrete fixed item, page, or headless extent
        // publication still starts at its existing clamped position.
        let wheel_pixel_start = attachment.is_some()
            && update.fixed_item_extent.is_some()
            && state.fixed_extent_start.is_none()
            && matches!(
                state.pending_initial_offset,
                Some(crate::controller::InitialOffset::Pixels(_))
            );
        let persistence = if state.fixed_viewport_offset {
            // Fixed raw offsets accept dimension changes without clamping or
            // inheriting pixels from a different position.
            None
        } else if let Some((offset, zero_page)) = handoff {
            // The controller changed, not the viewport position. An incoming
            // initial item or restoration cannot replace that live position.
            state.pending_jump_offset = None;
            state.pending_restored_offset = None;
            state.pending_initial_offset = None;
            if let Some(page) = zero_page {
                state.cached_zero_page = Some(page);
            }
            let next = offset.clamp(min, max);
            if next != state.offset {
                state.offset = next;
                state.revision += 1;
            }
            None
        } else if let Some(requested) = state.pending_jump_offset {
            let next = requested.clamp(min, max);
            if next != state.offset {
                state.offset = next;
                state.revision += 1;
            }
            if requested <= max {
                state.pending_jump_offset = None;
            }
            None
        } else if let Some(stored) = state.pending_restored_offset {
            let page = state
                .restoration
                .as_ref()
                .and_then(|binding| binding.page_fraction);
            // A saved page has no pixel coordinate until the viewport is
            // sized. Restore it using the live dimension, not the old one.
            let requested = match page {
                Some(fraction) if viewport > 0. => {
                    Some(crate::pixels_for_page(stored, viewport, fraction))
                }
                Some(_) => None,
                None => Some(stored),
            };
            if let Some(restored) = requested {
                let next = restored.clamp(min, max);
                if next != state.offset {
                    state.offset = next;
                    state.revision += 1;
                }
                state.pending_initial_offset = None;
                // Don't replace saved data with an early short-content
                // clamp while asynchronous content is still growing.
                if (min..=max).contains(&restored) {
                    state.pending_restored_offset = None;
                    if let Some(restoration) = &state.restoration {
                        restoration.scope.note_restoration_outcome(1, 0);
                    }
                }
            }
            None
        } else if let Some(initial) = state
            .pending_initial_offset
            .take_if(|_| viewport > 0.)
            .map(|initial| initial.resolve(viewport))
            .or_else(|| {
                (viewport > 0.).then_some(())?;
                Some(crate::pixels_for_page(
                    cached_page?,
                    viewport,
                    page_fraction?,
                ))
            })
            .or(fixed_start)
        {
            // The initial position is never persisted as a user scroll.
            let next = if wheel_pixel_start {
                if !(min..=max).contains(&initial) {
                    state.pending_settle = true;
                    state.springing_back = true;
                }
                initial
            } else {
                initial.clamp(min, max)
            };
            if next != state.offset {
                state.offset = next;
                state.revision += 1;
            }
            None
        } else {
            let resize_fraction = page_fraction
                .filter(|_| old_viewport > 0. && (old_viewport - viewport).abs() > f32::EPSILON);
            let next = if let Some(fraction) = resize_fraction {
                // The PagePosition owns this correction, independent of
                // whether its physics will snap once scrolling settles.
                let page = crate::controller::page_for_resized_viewport(
                    old_offset,
                    old_viewport,
                    viewport,
                    fraction,
                );
                crate::pixels_for_page(page, viewport, fraction).clamp(min, max)
            } else if update.correct_on_box_resize
                && (min != old_min_offset || max != old_max_offset || viewport != old_viewport)
            {
                // RenderSingleChildViewport corrects its pixels after
                // measuring the box, before applying content dimensions.
                // Sliver viewports instead leave a live ballistic sample
                // to range-maintaining physics.
                old_offset.clamp(min, max)
            } else if update.physics.is_range_maintaining()
                && state.effective_activity_velocity() != 0.
            {
                // Flutter leaves an already driven position on its trajectory.
                // A drag reports zero here, and jump-implied loading velocity
                // must not disable layout corrections.
                old_offset
            } else if update.physics.is_range_maintaining()
                && (old_offset < old_min_offset || old_offset > old_max_offset)
            {
                // Flutter `RangeMaintainingScrollPhysics
                // .adjustPositionForNewDimensions`: an out-of-range position is
                // not forced into the new range, and shrinking content keeps
                // it no further beyond the trailing edge than it was. An
                // in-range position keeps its pixels and is clamped to the new
                // extents (`enforceBoundary`) below; it does not follow the
                // trailing edge.
                if old_offset < old_min_offset && min > old_min_offset {
                    min - (old_min_offset - old_offset)
                } else if old_offset > old_max_offset && max < old_max_offset {
                    max + (old_offset - old_max_offset)
                } else {
                    old_offset
                }
            } else if min == old_min_offset
                && max == old_max_offset
                && old_viewport == state.viewport_extent
                && (matches!(update.physics.boundary, BoundaryPhysics::Bouncing { .. })
                    || state.springing_back)
            {
                // The published content extent can change without moving the
                // scroll boundaries (for example, when anchoring a sliver
                // shorter than the viewport). Preserve visual overscroll
                // until the existing drag or spring settles against those
                // boundaries; layout must not snap it back in that frame.
                old_offset
            } else {
                old_offset.clamp(min, max)
            };
            if next != state.offset {
                state.offset = next;
                state.revision += 1;
                // Bouncing offsets are transient presentation state.
                (min..=max)
                    .contains(&next)
                    .then(|| (state.restoration_for_motion(), next))
            } else {
                None
            }
        };
        if (min..=max).contains(&state.offset) {
            state.springing_back = false;
        } else {
            state.activity_drag_blocks_children = false;
        }
        if matches!(update.physics.snap, SnapPhysics::PageViewport) {
            if previous_physics
                .is_some_and(|physics| !matches!(physics.snap, SnapPhysics::PageViewport))
            {
                // Like applying new dimensions to Flutter's idle position,
                // enabling page physics starts a zero-velocity ballistic.
                state.queue_idle_snap(update.physics);
            }
        } else if !matches!(update.physics.snap, SnapPhysics::FixedExtent { .. }) {
            state.pending_idle_snap = false;
        }
        ExtentPublication {
            persistence,
            content: state.content_extent,
            viewport: update.viewport,
            old_content,
            old_viewport,
            old_offset,
            notify_offset_change,
            explicit_bounds_changed,
            first_viewport_publication,
        }
    }

    /// Post-commit side effects shared by every publication path:
    /// restoration persistence plus Metrics/Update notifications. Runs
    /// after the state lock drops, so listeners never observe a
    /// half-committed record.
    pub(crate) fn finish_extent_publication(&self, publication: ExtentPublication) {
        if let Some((restoration, offset)) = publication.persistence {
            persist_scroll_offset(restoration, offset);
        }
        let next_offset = self.offset();
        if publication.first_viewport_publication
            || publication.explicit_bounds_changed
            || (publication.content.max(0.) - publication.old_content).abs() > f32::EPSILON
            || (publication.viewport.max(0.) - publication.old_viewport).abs() > f32::EPSILON
        {
            self.dispatch_notification(ScrollNotificationType::Metrics, 0., 0.);
        }
        if publication.notify_offset_change
            && (next_offset - publication.old_offset).abs() > f32::EPSILON
        {
            self.dispatch_notification(
                ScrollNotificationType::Update,
                next_offset - publication.old_offset,
                0.,
            );
        }
    }

    /// Settles this position according to a composed physics policy.
    ///
    /// Bouncing positions return to the nearest range boundary, while page or
    /// fixed-extent policies choose their deterministic snap target.  The
    /// operation is intentionally synchronous; the runtime can animate toward
    /// the returned target using its normal frame scheduler when desired.
    pub fn settle_physics(&self, physics: ScrollPhysics, velocity: f32) -> bool {
        let target = physics.snap_target_for_extent(
            self.offset(),
            velocity,
            self.min_offset(),
            self.max_offset(),
            self.viewport_extent(),
        );
        self.jump_to_position(target)
    }

    /// Preserves the visible logical anchor after content is inserted or
    /// removed before the current viewport. `delta_before_viewport` is the
    /// change in content extent before the anchor (positive for insertion,
    /// negative for removal). This is intentionally an explicit mutation
    /// operation so virtualized models can call it without forcing a rebuild.
    pub fn adjust_for_content_change(
        &self,
        delta_before_viewport: f32,
        physics: ScrollPhysics,
    ) -> bool {
        if !physics.is_range_maintaining() || !delta_before_viewport.is_finite() {
            return false;
        }
        let current = self.offset();
        self.jump_to_position(current + delta_before_viewport)
    }
}
