//! Renderer-independent sliver protocol values.
//!
//! A sliver is laid out in the viewport's main axis rather than receiving a
//! normal finite box. These values mirror the information exchanged by
//! Flutter's `RenderViewport` and `RenderSliver` without making the scroll
//! crate depend on widget or renderer types.

use std::{
    fmt,
    hash::{Hash, Hasher},
};

use incular_config::{Axis, AxisDirection, EdgeInsets, TextDirection};
use incular_core::{finite_non_negative, finite_or_zero};

/// Direction in which a sliver grows from its viewport center, independent
/// of the viewport's physical axis direction.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SliverGrowthDirection {
    #[default]
    Forward,
    Reverse,
}

impl SliverGrowthDirection {
    #[must_use]
    pub const fn reversed(self) -> Self {
        match self {
            Self::Forward => Self::Reverse,
            Self::Reverse => Self::Forward,
        }
    }
}

/// Resolves logical growth into the viewport's physical axis.
#[must_use]
pub const fn apply_growth_direction_to_axis_direction(
    axis: AxisDirection,
    growth: SliverGrowthDirection,
) -> AxisDirection {
    match growth {
        SliverGrowthDirection::Forward => axis,
        SliverGrowthDirection::Reverse => match axis {
            AxisDirection::Down => AxisDirection::Up,
            AxisDirection::Up => AxisDirection::Down,
            AxisDirection::Right => AxisDirection::Left,
            AxisDirection::Left => AxisDirection::Right,
        },
    }
}

/// The four dimensions an item-extent builder can read during sliver layout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SliverLayoutDimensions {
    pub scroll_offset: f32,
    pub preceding_scroll_extent: f32,
    pub viewport_main_axis_extent: f32,
    pub cross_axis_extent: f32,
}

impl Hash for SliverLayoutDimensions {
    fn hash<H: Hasher>(&self, state: &mut H) {
        for value in [
            self.scroll_offset,
            self.preceding_scroll_extent,
            self.viewport_main_axis_extent,
            self.cross_axis_extent,
        ] {
            (if value == 0. { 0 } else { value.to_bits() }).hash(state);
        }
    }
}

/// The user's logical scroll direction, independent of the physical axis.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash)]
pub enum SliverUserScrollDirection {
    #[default]
    Idle,
    Forward,
    Reverse,
}

impl SliverUserScrollDirection {
    /// Flips the direction for a sliver on the reverse side of a viewport.
    #[must_use]
    pub const fn reversed(self) -> Self {
        match self {
            Self::Idle => Self::Idle,
            Self::Forward => Self::Reverse,
            Self::Reverse => Self::Forward,
        }
    }
}

/// A snapshot of all violations in raw sliver constraints.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct SliverConstraintsValidationError {
    message: String,
}

/// The constraints supplied by a viewport to one sliver.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SliverConstraints {
    pub axis: Axis,
    pub reverse: bool,
    pub growth_direction: SliverGrowthDirection,
    /// Physical direction in which the sliver lays out across its main axis.
    pub cross_axis_direction: AxisDirection,
    /// Active user direction relative to this sliver's growth direction.
    pub user_scroll_direction: SliverUserScrollDirection,
    /// Ambient direction for slivers with logical edges, independent of the physical axis.
    pub text_direction: Option<TextDirection>,
    /// Ambient safe padding after consumption by ancestor safe-area slivers.
    pub safe_insets: EdgeInsets,
    pub scroll_offset: f32,
    pub preceding_scroll_extent: f32,
    pub overlap: f32,
    pub remaining_paint_extent: f32,
    pub cross_axis_extent: f32,
    pub viewport_main_axis_extent: f32,
    pub remaining_cache_extent: f32,
    pub cache_origin: f32,
}

impl Hash for SliverConstraints {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.axis.hash(state);
        self.reverse.hash(state);
        self.growth_direction.hash(state);
        self.cross_axis_direction.hash(state);
        self.user_scroll_direction.hash(state);
        self.text_direction.hash(state);
        self.safe_insets.hash(state);
        for value in [
            self.scroll_offset,
            self.preceding_scroll_extent,
            self.overlap,
            self.remaining_paint_extent,
            self.cross_axis_extent,
            self.viewport_main_axis_extent,
            self.remaining_cache_extent,
            self.cache_origin,
        ] {
            (if value == 0. { 0 } else { value.to_bits() }).hash(state);
        }
    }
}

impl SliverConstraints {
    /// Creates normalized constraints for one sliver.
    #[must_use]
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        axis: Axis,
        reverse: bool,
        scroll_offset: f32,
        preceding_scroll_extent: f32,
        overlap: f32,
        remaining_paint_extent: f32,
        cross_axis_extent: f32,
        viewport_main_axis_extent: f32,
        remaining_cache_extent: f32,
        cache_origin: f32,
    ) -> Self {
        Self {
            axis,
            reverse,
            growth_direction: SliverGrowthDirection::Forward,
            cross_axis_direction: if axis.is_vertical() {
                AxisDirection::Right
            } else {
                AxisDirection::Down
            },
            user_scroll_direction: SliverUserScrollDirection::Idle,
            text_direction: None,
            safe_insets: EdgeInsets::ZERO,
            scroll_offset: finite_non_negative(scroll_offset),
            // Unlike geometry used for positioning, this is a logical
            // prefix. A preceding lazy sliver need not know its end yet.
            preceding_scroll_extent: if preceding_scroll_extent == f32::INFINITY {
                f32::INFINITY
            } else {
                finite_non_negative(preceding_scroll_extent)
            },
            overlap: finite_or_zero(overlap),
            remaining_paint_extent: finite_non_negative(remaining_paint_extent),
            cross_axis_extent: finite_non_negative(cross_axis_extent),
            viewport_main_axis_extent: finite_non_negative(viewport_main_axis_extent),
            remaining_cache_extent: finite_non_negative(remaining_cache_extent),
            cache_origin: finite_or_zero(cache_origin),
        }
    }

    #[must_use]
    pub const fn axis_direction(self) -> AxisDirection {
        match (self.axis, self.reverse) {
            (Axis::Vertical, false) => AxisDirection::Down,
            (Axis::Vertical, true) => AxisDirection::Up,
            (Axis::Horizontal, false) => AxisDirection::Right,
            (Axis::Horizontal, true) => AxisDirection::Left,
        }
    }

    #[must_use]
    pub const fn with_axis_direction(mut self, direction: AxisDirection) -> Self {
        self.axis = direction.axis();
        self.reverse = direction.is_reversed();
        self
    }

    /// Expresses growth relative to the canonical physical down/right axes.
    #[must_use]
    pub const fn normalized_growth_direction(self) -> SliverGrowthDirection {
        if self.reverse {
            self.growth_direction.reversed()
        } else {
            self.growth_direction
        }
    }

    /// Projects the current constraints into their item-extent dimensions.
    #[must_use]
    pub const fn layout_dimensions(self) -> SliverLayoutDimensions {
        SliverLayoutDimensions {
            scroll_offset: self.scroll_offset,
            preceding_scroll_extent: self.preceding_scroll_extent,
            viewport_main_axis_extent: self.viewport_main_axis_extent,
            cross_axis_extent: self.cross_axis_extent,
        }
    }

    /// Checks raw values without normalizing them first.
    pub fn validate(self) -> Result<(), SliverConstraintsValidationError> {
        self.validate_with_directions(self.cross_axis_direction, self.user_scroll_direction)
    }

    /// Validates a viewport's raw constraints with its independently
    /// supplied physical cross axis and user direction for diagnostics.
    pub fn validate_with_directions(
        self,
        cross_axis: AxisDirection,
        user_direction: SliverUserScrollDirection,
    ) -> Result<(), SliverConstraintsValidationError> {
        use ConstraintSign::{Any, NonNegative, NonPositive};
        let mut errors = String::new();
        check_constraint_number(&mut errors, "scrollOffset", self.scroll_offset, Any);
        check_constraint_number(&mut errors, "overlap", self.overlap, Any);
        check_constraint_number(&mut errors, "crossAxisExtent", self.cross_axis_extent, Any);
        check_constraint_number(&mut errors, "scrollOffset", self.scroll_offset, NonNegative);
        // The normalized check is independent of all numeric diagnostics.
        let same_axis = self.axis == cross_axis.axis();
        if same_axis {
            errors.push_str(
                "  The \"axisDirection\" and the \"crossAxisDirection\" are along the same axis.\n",
            );
        }
        for (name, value, sign) in [
            (
                "viewportMainAxisExtent",
                self.viewport_main_axis_extent,
                NonNegative,
            ),
            (
                "remainingPaintExtent",
                self.remaining_paint_extent,
                NonNegative,
            ),
            (
                "remainingCacheExtent",
                self.remaining_cache_extent,
                NonNegative,
            ),
            ("cacheOrigin", self.cache_origin, NonPositive),
            (
                "precedingScrollExtent",
                self.preceding_scroll_extent,
                NonNegative,
            ),
        ] {
            check_constraint_number(&mut errors, name, value, sign);
        }
        if !(self.scroll_offset >= 0.
            && self.cross_axis_extent >= 0.
            && !same_axis
            && self.viewport_main_axis_extent >= 0.
            && self.remaining_paint_extent >= 0.)
        {
            errors.push_str("  The constraints are not normalized.\n");
        }
        if errors.is_empty() {
            Ok(())
        } else {
            let display = SliverConstraintsDiagnostic {
                constraints: self,
                cross_axis,
                user_direction,
            };
            Err(SliverConstraintsValidationError {
                message: format!(
                    "SliverConstraints is not valid:\n{errors}The offending constraints were:\n  {display}"
                ),
            })
        }
    }

    /// Returns the visible interval in this sliver's local coordinates.
    #[must_use]
    pub fn visible_interval(self, scroll_extent: f32) -> (f32, f32) {
        let extent = finite_non_negative(scroll_extent);
        let start = self.scroll_offset.min(extent);
        let end = (start + self.remaining_paint_extent).min(extent);
        (start, end.max(start))
    }
}

enum ConstraintSign {
    Any,
    NonNegative,
    NonPositive,
}

fn check_constraint_number(errors: &mut String, name: &str, value: f32, sign: ConstraintSign) {
    use std::fmt::Write as _;
    if value.is_nan() {
        let suffix = match sign {
            ConstraintSign::Any => ".",
            ConstraintSign::NonNegative => ", expected greater than or equal to zero.",
            ConstraintSign::NonPositive => ", expected less than or equal to zero.",
        };
        let _ = writeln!(errors, "  The \"{name}\" is NaN{suffix}");
    } else if matches!(sign, ConstraintSign::NonNegative) && value < 0. {
        let _ = writeln!(errors, "  The \"{name}\" is negative.");
    } else if matches!(sign, ConstraintSign::NonPositive) && value > 0. {
        let _ = writeln!(errors, "  The \"{name}\" is positive.");
    }
}

struct FlutterDiagnosticDouble(f32);

impl fmt::Display for FlutterDiagnosticDouble {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let value = self.0;
        if value == f32::INFINITY {
            f.write_str("Infinity")
        } else if value == f32::NEG_INFINITY {
            f.write_str("-Infinity")
        } else {
            let rounded = (f64::from(value) * 10.).round() / 10.;
            write!(f, "{rounded:.1}")
        }
    }
}

struct SliverConstraintsDiagnostic {
    constraints: SliverConstraints,
    cross_axis: AxisDirection,
    user_direction: SliverUserScrollDirection,
}

impl fmt::Display for SliverConstraintsDiagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fn axis_name(direction: AxisDirection) -> &'static str {
            match direction {
                AxisDirection::Up => "up",
                AxisDirection::Down => "down",
                AxisDirection::Left => "left",
                AxisDirection::Right => "right",
            }
        }
        let c = self.constraints;
        let growth = match c.growth_direction {
            SliverGrowthDirection::Forward => "forward",
            SliverGrowthDirection::Reverse => "reverse",
        };
        let user = match self.user_direction {
            SliverUserScrollDirection::Idle => "idle",
            SliverUserScrollDirection::Forward => "forward",
            SliverUserScrollDirection::Reverse => "reverse",
        };
        write!(
            f,
            "SliverConstraints(AxisDirection.{}, GrowthDirection.{growth}, ScrollDirection.{user}, scrollOffset: {}, precedingScrollExtent: {}, remainingPaintExtent: {}",
            axis_name(c.axis_direction()),
            FlutterDiagnosticDouble(c.scroll_offset),
            FlutterDiagnosticDouble(c.preceding_scroll_extent),
            FlutterDiagnosticDouble(c.remaining_paint_extent),
        )?;
        if c.overlap != 0. {
            write!(f, ", overlap: {}", FlutterDiagnosticDouble(c.overlap))?;
        }
        write!(
            f,
            ", crossAxisExtent: {}, crossAxisDirection: AxisDirection.{}, viewportMainAxisExtent: {}, remainingCacheExtent: {}, cacheOrigin: {})",
            FlutterDiagnosticDouble(c.cross_axis_extent),
            axis_name(self.cross_axis),
            FlutterDiagnosticDouble(c.viewport_main_axis_extent),
            FlutterDiagnosticDouble(c.remaining_cache_extent),
            FlutterDiagnosticDouble(c.cache_origin),
        )
    }
}

impl fmt::Display for SliverConstraints {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(
            &SliverConstraintsDiagnostic {
                constraints: *self,
                cross_axis: self.cross_axis_direction,
                user_direction: self.user_scroll_direction,
            },
            f,
        )
    }
}

/// The result returned by a sliver after layout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SliverGeometry {
    pub scroll_extent: f32,
    pub paint_extent: f32,
    pub layout_extent: f32,
    pub max_paint_extent: f32,
    /// Main-axis space a pinned sliver can permanently cover at the
    /// viewport's leading edge. A merely floating sliver reports zero.
    pub max_scroll_obstruction_extent: f32,
    pub hit_test_extent: f32,
    pub paint_origin: f32,
    pub cache_extent: f32,
    pub visible: bool,
    pub has_visual_overflow: bool,
    /// A sliver can request a correction after a measurement changes the
    /// content before the current anchor.
    pub scroll_offset_correction: Option<f32>,
}

/// An inconsistency returned by a custom sliver's layout.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum SliverGeometryValidationError {
    #[error("sliver {field} must be nonnegative (got {value})")]
    NegativeExtent { field: &'static str, value: f32 },
    #[error("sliver layoutExtent {layout} exceeds paintExtent {paint}")]
    LayoutExceedsPaint { layout: f32, paint: f32 },
    #[error("sliver maxPaintExtent {maximum} is less than paintExtent {paint}")]
    MaxPaintTooSmall { maximum: f32, paint: f32 },
    #[error("sliver scrollOffsetCorrection must be nonzero when supplied")]
    ZeroCorrection,
}

/// Flutter's concise render diagnostics omit fields at their protocol
/// defaults. Debug remains available for the complete Rust structure.
impl fmt::Display for SliverGeometry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fn field(f: &mut fmt::Formatter<'_>, name: &str, value: f32) -> fmt::Result {
            write!(f, ", {name}: {}", FlutterDiagnosticDouble(value))
        }

        write!(
            f,
            "SliverGeometry(scrollExtent: {}",
            FlutterDiagnosticDouble(self.scroll_extent)
        )?;
        if self.paint_extent > 0. {
            field(f, "paintExtent", self.paint_extent)?;
            if !self.visible {
                f.write_str(" but not painting")?;
            }
        } else if self.paint_extent == 0. {
            if self.visible {
                field(f, "paintExtent", self.paint_extent)?;
            } else {
                f.write_str(", hidden")?;
            }
        } else {
            field(f, "paintExtent", self.paint_extent)?;
            f.write_str(" (!)")?;
        }
        if self.paint_origin != 0. {
            field(f, "paintOrigin", self.paint_origin)?;
        }
        if self.layout_extent != self.paint_extent {
            field(f, "layoutExtent", self.layout_extent)?;
        }
        field(f, "maxPaintExtent", self.max_paint_extent)?;
        if self.hit_test_extent != self.paint_extent {
            field(f, "hitTestExtent", self.hit_test_extent)?;
        }
        if self.has_visual_overflow {
            f.write_str(", hasVisualOverflow: true")?;
        }
        if let Some(offset) = self.scroll_offset_correction {
            field(f, "scrollOffsetCorrection", offset)?;
        }
        if self.cache_extent != 0. {
            field(f, "cacheExtent", self.cache_extent)?;
        }
        f.write_str(")")
    }
}

impl Default for SliverGeometry {
    fn default() -> Self {
        Self::ZERO
    }
}

impl SliverGeometry {
    /// An empty geometry result.
    pub const ZERO: Self = Self {
        scroll_extent: 0.,
        paint_extent: 0.,
        layout_extent: 0.,
        max_paint_extent: 0.,
        max_scroll_obstruction_extent: 0.,
        hit_test_extent: 0.,
        paint_origin: 0.,
        cache_extent: 0.,
        visible: false,
        has_visual_overflow: false,
        scroll_offset_correction: None,
    };

    /// Builds ordinary flowing geometry for a sliver with `scroll_extent`.
    #[must_use]
    pub fn from_scroll_extent(constraints: SliverConstraints, scroll_extent: f32) -> Self {
        let scroll_extent = finite_non_negative(scroll_extent);
        let visible_start = constraints.scroll_offset.min(scroll_extent);
        let paint_extent = (scroll_extent - visible_start)
            .min(constraints.remaining_paint_extent)
            .max(0.);
        let layout_extent = paint_extent.min(scroll_extent).max(0.);
        let cache_start = (constraints.scroll_offset + constraints.cache_origin).max(0.);
        let cache_extent = (scroll_extent - cache_start)
            .min(constraints.remaining_cache_extent.max(0.))
            .max(0.);
        Self {
            scroll_extent,
            paint_extent,
            layout_extent,
            max_paint_extent: scroll_extent,
            max_scroll_obstruction_extent: 0.,
            hit_test_extent: paint_extent,
            paint_origin: 0.,
            cache_extent,
            visible: paint_extent > 0.,
            has_visual_overflow: visible_start > 0.
                || scroll_extent > constraints.remaining_paint_extent,
            scroll_offset_correction: None,
        }
    }

    /// Checks the same extent relationships as Flutter's debug validator
    /// without normalizing the inputs or panicking.
    pub fn validate(self) -> Result<(), SliverGeometryValidationError> {
        use SliverGeometryValidationError::*;
        for (field, value) in [
            ("scrollExtent", self.scroll_extent),
            ("paintExtent", self.paint_extent),
            ("layoutExtent", self.layout_extent),
            ("cacheExtent", self.cache_extent),
        ] {
            if value < 0. || value.is_nan() {
                return Err(NegativeExtent { field, value });
            }
        }
        if self.layout_extent > self.paint_extent {
            return Err(LayoutExceedsPaint {
                layout: self.layout_extent,
                paint: self.paint_extent,
            });
        }
        const PRECISION_ERROR_TOLERANCE: f64 = 1e-10;
        if f64::from(self.paint_extent) - f64::from(self.max_paint_extent)
            > PRECISION_ERROR_TOLERANCE
        {
            return Err(MaxPaintTooSmall {
                maximum: self.max_paint_extent,
                paint: self.paint_extent,
            });
        }
        if self.hit_test_extent < 0. || self.hit_test_extent.is_nan() {
            return Err(NegativeExtent {
                field: "hitTestExtent",
                value: self.hit_test_extent,
            });
        }
        if self.scroll_offset_correction == Some(0.) {
            return Err(ZeroCorrection);
        }
        Ok(())
    }

    /// Returns a copy with bounded, internally consistent values.
    #[must_use]
    pub fn normalized(self) -> Self {
        // A negative/non-finite scroll extent means the producer did not
        // return usable geometry. Treat the whole result as empty instead of
        // allowing an unrelated max-paint value to keep a phantom sliver
        // alive.
        if !self.scroll_extent.is_finite() || self.scroll_extent < 0. {
            return Self {
                scroll_offset_correction: self
                    .scroll_offset_correction
                    .filter(|value| value.is_finite()),
                ..Self::ZERO
            };
        }
        let scroll_extent = finite_non_negative(self.scroll_extent);
        let max_paint_extent = finite_non_negative(self.max_paint_extent).max(scroll_extent);
        let paint_extent = finite_non_negative(self.paint_extent).min(max_paint_extent);
        let layout_extent = finite_non_negative(self.layout_extent).min(paint_extent);
        Self {
            scroll_extent,
            paint_extent,
            layout_extent,
            max_paint_extent,
            max_scroll_obstruction_extent: finite_non_negative(self.max_scroll_obstruction_extent),
            hit_test_extent: finite_non_negative(self.hit_test_extent),
            paint_origin: finite_or_zero(self.paint_origin),
            cache_extent: finite_non_negative(self.cache_extent),
            visible: self.visible && paint_extent > 0.,
            has_visual_overflow: self.has_visual_overflow,
            scroll_offset_correction: self
                .scroll_offset_correction
                .filter(|value| value.is_finite()),
        }
    }
}
