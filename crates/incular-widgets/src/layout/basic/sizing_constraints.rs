//! Size, intrinsic measurement, and constraint-manipulation primitives.

use std::{fmt, rc::Rc};

use incular_config::{
    Alignment, Axis, Clip, ConstraintError, Constraints, TextDirection, ViewConstraints,
};
use incular_core::Size;
use typed_builder::TypedBuilder;

use crate::tree::{ChildLayoutMode, ConstraintMapper};
use crate::{Widget, WidgetKind, macros::widget_from_kind};

/// A box with a specified size.
#[derive(Clone, Debug, PartialEq, TypedBuilder)]
pub struct SizedBox {
    #[builder(default, setter(strip_option))]
    width: Option<f32>,
    #[builder(default, setter(strip_option))]
    height: Option<f32>,
    #[builder(default, setter(strip_option, into))]
    pub(super) child: Option<Widget>,
}

impl Default for SizedBox {
    fn default() -> Self {
        Self::new()
    }
}

impl SizedBox {
    /// Creates an empty or unconstrained SizedBox.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            width: None,
            height: None,
            child: None,
        }
    }

    /// Creates a SizedBox with explicit dimensions and optional child.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn from_dimensions(
        width: Option<f32>,
        height: Option<f32>,
        child: Option<impl Into<Widget>>,
    ) -> Self {
        Self {
            width,
            height,
            child: child.map(Into::into),
        }
    }

    /// Sets the child widget.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn child(mut self, child: impl Into<Widget>) -> Self {
        self.child = Some(child.into());
        self
    }

    /// Sets explicit width.
    #[must_use]
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// Sets explicit height.
    #[must_use]
    pub fn height(mut self, height: f32) -> Self {
        self.height = Some(height);
        self
    }

    /// Convenience constructor for square box.
    #[must_use]
    pub fn square(dimension: f32) -> Self {
        Self {
            width: Some(dimension),
            height: Some(dimension),
            child: None,
        }
    }

    /// Uses both dimensions of a size, or leaves them unspecified for `None`.
    #[must_use]
    pub fn from_size(size: impl Into<Option<Size>>) -> Self {
        let size = size.into();
        Self {
            width: size.map(|size| size.width),
            height: size.map(|size| size.height),
            child: None,
        }
    }

    /// The requested width, before applying the incoming layout constraints.
    #[must_use]
    pub const fn get_width(&self) -> Option<f32> {
        self.width
    }

    /// The requested height, before applying the incoming layout constraints.
    #[must_use]
    pub const fn get_height(&self) -> Option<f32> {
        self.height
    }

    /// Shrinks to zero size or tight minimum child constraints.
    #[must_use]
    pub const fn shrink() -> Self {
        Self {
            width: Some(0.0),
            height: Some(0.0),
            child: None,
        }
    }

    /// Expands to match parent constraints.
    #[must_use]
    pub const fn expand() -> Self {
        Self {
            width: Some(f32::INFINITY),
            height: Some(f32::INFINITY),
            child: None,
        }
    }

    /// Creates an empty SizedBox.
    #[must_use]
    pub fn empty() -> Self {
        Self::new()
    }
}

impl From<SizedBox> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: SizedBox) -> Self {
        let finite_dimension = |dimension: Option<f32>| {
            dimension
                .filter(|size| size.is_finite())
                .map(|size| size.max(0.))
        };
        let width = finite_dimension(value.width);
        let height = finite_dimension(value.height);
        let constraints = Constraints::new(
            width.unwrap_or(0.),
            width.unwrap_or(f32::INFINITY),
            height.unwrap_or(0.),
            height.unwrap_or(f32::INFINITY),
        );
        // Even a dimensionless SizedBox owns its child slot. Eliding that
        // node loses the difference between a direct child and a GlobalKey
        // that moves inside the proxy. A childless proxy sizes itself
        // without mounting an extra transparent drawable.
        Widget::from_kind(WidgetKind::Constrained {
            constraints: constraints.into(),
            fill_axes: (
                value.width == Some(f32::INFINITY),
                value.height == Some(f32::INFINITY),
            ),
            is_sized_box: true,
            child: value.child,
        })
    }
}

/// Imposes additional layout constraints on its child.
#[derive(Clone, Debug, PartialEq, TypedBuilder)]
pub struct ConstrainedBox {
    constraints: Constraints,
    #[builder(default, setter(skip))]
    fill_axes: (bool, bool),
    #[builder(default, setter(strip_option, into))]
    child: Option<Widget>,
}

impl ConstrainedBox {
    /// Creates a ConstrainedBox.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(constraints: Constraints, child: impl Into<Widget>) -> Self {
        Self {
            constraints,
            fill_axes: (false, false),
            child: Some(child.into()),
        }
    }

    /// Applies changing constraints directly to this render object. Unlike a
    /// transform, this can resize the child and relayout dependent ancestors.
    /// Returns the composed widget, ready for a key or semantics.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn bound(
        constraints: impl Into<crate::Property<Constraints>>,
        child: impl Into<Widget>,
    ) -> Widget {
        Widget::from_kind(WidgetKind::Constrained {
            constraints: constraints.into(),
            fill_axes: (false, false),
            is_sized_box: false,
            child: Some(child.into()),
        })
    }

    /// An empty box whose size is the enforced minimum on each axis.
    #[must_use]
    pub const fn empty(constraints: Constraints) -> Self {
        Self {
            constraints,
            fill_axes: (false, false),
            child: None,
        }
    }

    /// The finite-minimum layout constraints carried by this proxy.
    /// [Self::raw_additional_constraints] also reports infinite fill requests.
    #[must_use]
    pub const fn additional_constraints(&self) -> Constraints {
        self.constraints
    }

    /// Replaces the additional constraints while retaining the child.
    #[must_use]
    pub fn with_additional_constraints(mut self, constraints: Constraints) -> Self {
        self.constraints = constraints;
        self.fill_axes = (false, false);
        self
    }

    /// Preserves a tight positive-infinite bound as a parent-fill request,
    /// without admitting an infinite minimum to ordinary layout constraints.
    /// A filled axis takes the parent's maximum if that maximum is finite.
    /// Without a finite parent maximum that axis is left unconstrained.
    /// Intrinsic measurement still reports the child's natural extent there.
    pub fn try_with_raw_additional_constraints(
        mut self,
        bounds: ViewConstraints,
    ) -> Result<Self, ConstraintError> {
        let fill_width = bounds.min_width == f32::INFINITY && bounds.max_width == f32::INFINITY;
        let fill_height = bounds.min_height == f32::INFINITY && bounds.max_height == f32::INFINITY;
        self.constraints = Constraints::try_new(
            if fill_width { 0. } else { bounds.min_width },
            bounds.max_width,
            if fill_height { 0. } else { bounds.min_height },
            bounds.max_height,
        )?;
        self.fill_axes = (fill_width, fill_height);
        Ok(self)
    }

    /// Reads the declared bounds, including any tight positive-infinite axes.
    #[must_use]
    pub fn raw_additional_constraints(&self) -> ViewConstraints {
        let mut bounds = ViewConstraints::from(self.constraints);
        if self.fill_axes.0 {
            bounds.min_width = f32::INFINITY;
        }
        if self.fill_axes.1 {
            bounds.min_height = f32::INFINITY;
        }
        bounds
    }
}

impl From<ConstrainedBox> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: ConstrainedBox) -> Self {
        Widget::from_kind(WidgetKind::Constrained {
            constraints: value.constraints.into(),
            fill_axes: value.fill_axes,
            is_sized_box: false,
            child: value.child,
        })
    }
}

/// Applies maximum dimensions only when incoming constraints are unbounded.
#[derive(Clone, Debug, PartialEq, TypedBuilder)]
pub struct LimitedBox {
    #[builder(
        default = f32::INFINITY,
        setter(transform = |limit: f32| limit.max(0.0))
    )]
    max_width: f32,
    #[builder(
        default = f32::INFINITY,
        setter(transform = |limit: f32| limit.max(0.0))
    )]
    max_height: f32,
    #[builder(default, setter(strip_option, into))]
    child: Option<Widget>,
}

impl Default for LimitedBox {
    fn default() -> Self {
        Self {
            max_width: f32::INFINITY,
            max_height: f32::INFINITY,
            child: None,
        }
    }
}

impl LimitedBox {
    /// Creates a LimitedBox with a child.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self::default().child(child)
    }

    /// Creates a LimitedBox without a child. It takes the parent's minimum size.
    #[must_use]
    pub fn empty() -> Self {
        Self::default()
    }

    /// Sets the child to constrain.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn child(mut self, child: impl Into<Widget>) -> Self {
        self.child = Some(child.into());
        self
    }

    /// Maximum width applied to an unbounded width constraint.
    #[must_use]
    pub const fn width_limit(&self) -> f32 {
        self.max_width
    }

    /// Maximum height applied to an unbounded height constraint.
    #[must_use]
    pub const fn height_limit(&self) -> f32 {
        self.max_height
    }

    /// Sets the limit for unbounded width.
    #[must_use]
    pub fn max_width(mut self, max_width: f32) -> Self {
        self.max_width = max_width.max(0.0);
        self
    }

    /// Sets the limit for unbounded height.
    #[must_use]
    pub fn max_height(mut self, max_height: f32) -> Self {
        self.max_height = max_height.max(0.0);
        self
    }
}

widget_from_kind!(LimitedBox => Limited { max_width, max_height, child });

/// Determines the box size when the child does not fill its parent's bounds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OverflowBoxFit {
    /// Reserves the full finite space permitted by the parent.
    #[default]
    Max,
    /// Sizes to its child within the parent's bounds.
    DeferToChild,
}

/// Allows a child to overflow its bounds. Defaults to reserving the parent's
/// maximum size; select [OverflowBoxFit::DeferToChild] to shrink-wrap it.
#[derive(Clone, Debug, PartialEq, TypedBuilder)]
pub struct OverflowBox {
    #[builder(default, setter(strip_option))]
    min_width: Option<f32>,
    #[builder(default, setter(strip_option))]
    max_width: Option<f32>,
    #[builder(default, setter(strip_option))]
    min_height: Option<f32>,
    #[builder(default, setter(strip_option))]
    max_height: Option<f32>,
    #[builder(default = crate::AlignmentGeometry::Physical(Alignment::CENTER), setter(into))]
    alignment: crate::AlignmentGeometry,
    #[builder(default)]
    fit: OverflowBoxFit,
    #[builder(default, setter(strip_option, into))]
    child: Option<Widget>,
}

impl OverflowBox {
    /// Creates an OverflowBox.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self::empty().child(child)
    }

    /// Creates an OverflowBox without a child.
    #[must_use]
    pub fn empty() -> Self {
        Self {
            min_width: None,
            max_width: None,
            min_height: None,
            max_height: None,
            alignment: Alignment::CENTER.into(),
            fit: OverflowBoxFit::Max,
            child: None,
        }
    }

    /// Sets or replaces the child.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn child(mut self, child: impl Into<Widget>) -> Self {
        self.child = Some(child.into());
        self
    }

    /// Chooses how to size this box independently of the child constraints.
    #[must_use]
    pub fn fit(mut self, fit: OverflowBoxFit) -> Self {
        self.fit = fit;
        self
    }

    /// Aligns the child within the box. Defaults to centered, as in Flutter's
    /// `OverflowBox`; an overflowing child is shifted by half of its excess.
    #[must_use]
    pub fn alignment(mut self, alignment: impl Into<crate::AlignmentGeometry>) -> Self {
        self.alignment = alignment.into();
        self
    }

    #[must_use]
    pub fn min_width(mut self, value: f32) -> Self {
        self.min_width = Some(value);
        self
    }

    #[must_use]
    pub fn max_width(mut self, value: f32) -> Self {
        self.max_width = Some(value);
        self
    }

    #[must_use]
    pub fn min_height(mut self, value: f32) -> Self {
        self.min_height = Some(value);
        self
    }

    #[must_use]
    pub fn max_height(mut self, value: f32) -> Self {
        self.max_height = Some(value);
        self
    }
}

widget_from_kind!(OverflowBox => Overflow { min_width, max_width, min_height, max_height, alignment, fit, child });

/// Allows its child to size naturally without parent constraints.
#[derive(Clone, Debug, PartialEq, TypedBuilder)]
pub struct UnconstrainedBox {
    #[builder(default, setter(strip_option))]
    constrained_axis: Option<Axis>,
    #[builder(default = crate::AlignmentGeometry::Physical(Alignment::CENTER), setter(into))]
    alignment: crate::AlignmentGeometry,
    #[builder(default, setter(strip_option))]
    text_direction: Option<TextDirection>,
    #[builder(default = Clip::None)]
    clip_behavior: Clip,
    #[builder(default, setter(strip_option, into))]
    child: Option<Widget>,
}

impl Default for UnconstrainedBox {
    fn default() -> Self {
        Self::empty()
    }
}

impl UnconstrainedBox {
    /// Creates an UnconstrainedBox.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self::empty().child(child)
    }

    #[must_use]
    pub const fn empty() -> Self {
        Self {
            constrained_axis: None,
            alignment: crate::AlignmentGeometry::Physical(Alignment::CENTER),
            text_direction: None,
            clip_behavior: Clip::None,
            child: None,
        }
    }

    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn child(mut self, child: impl Into<Widget>) -> Self {
        self.child = Some(child.into());
        self
    }

    /// Aligns the child within the box. Defaults to centered, as in Flutter's
    /// `UnconstrainedBox`; an overflowing child is shifted by half of its excess.
    #[must_use]
    pub fn alignment(mut self, alignment: impl Into<crate::AlignmentGeometry>) -> Self {
        self.alignment = alignment.into();
        self
    }

    /// Retains constraints along a specific axis while loosening the orthogonal axis.
    #[must_use]
    pub fn constrained_axis(mut self, axis: Axis) -> Self {
        self.constrained_axis = Some(axis);
        self
    }
    /// Clips only when the unconstrained child overflows this box.
    /// Overrides the direction used to resolve logical alignment.
    #[must_use]
    pub fn text_direction(mut self, direction: TextDirection) -> Self {
        self.text_direction = Some(direction);
        self
    }

    #[must_use]
    pub fn clip_behavior(mut self, behavior: Clip) -> Self {
        self.clip_behavior = behavior;
        self
    }
}

impl fmt::Display for UnconstrainedBox {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "UnconstrainedBox(alignment: {}", self.alignment)?;
        if let Some(axis) = self.constrained_axis {
            let axis = match axis {
                Axis::Horizontal => "horizontal",
                Axis::Vertical => "vertical",
            };
            write!(f, ", constrainedAxis: {axis}")?;
        }
        if let Some(direction) = self.text_direction {
            let direction = match direction {
                TextDirection::Ltr => "ltr",
                TextDirection::Rtl => "rtl",
            };
            write!(f, ", textDirection: {direction}")?;
        }
        f.write_str(")")
    }
}

impl From<UnconstrainedBox> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: UnconstrainedBox) -> Self {
        Widget::from_kind(WidgetKind::Unconstrained {
            constrained_axis: value.constrained_axis,
            alignment: value.alignment,
            text_direction: value.text_direction,
            transform: None,
            clip_behavior: value.clip_behavior,
            child: value.child,
        })
    }
}

/// Rebuilds a subtree when incoming layout constraints change.
#[derive(Clone)]
pub struct LayoutBuilder {
    builder: Rc<crate::tree::LayoutBuilderCallback>,
    rebuild_key: Option<crate::tree::Key>,
    #[cfg(debug_assertions)]
    source: &'static std::panic::Location<'static>,
}

impl LayoutBuilder {
    /// Creates a LayoutBuilder with a constraint builder closure.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(
        builder: impl for<'a> Fn(&crate::BuildContext<'a>, Constraints) -> Widget + 'static,
    ) -> Self {
        Self {
            builder: Rc::new(builder),
            rebuild_key: None,
            #[cfg(debug_assertions)]
            source: std::panic::Location::caller(),
        }
    }

    /// Rebuilds for this descriptor only when the key changes. Constraints
    /// and dependencies still invalidate the builder normally; their next
    /// invocation uses the newest closure. This key does not change the
    /// identity of the mounted element.
    #[must_use]
    pub fn rebuild_key(mut self, key: impl Into<crate::tree::Key>) -> Self {
        self.rebuild_key = Some(key.into());
        self
    }
}

impl From<LayoutBuilder> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: LayoutBuilder) -> Self {
        Widget::from_kind(WidgetKind::LayoutBuilder {
            preview_layout: Default::default(),
            rebuild_when: value
                .rebuild_key
                .map(|key| Box::new(crate::tree::RebuildWhen::KeyChanges(key))),
            builder: value.builder,
            environment: None,
            environment_boundary: false,
            revision: None,
            constraint_dependent: true,
            retained: None,
            static_child: None,
            direction_requirement: None,
            #[cfg(debug_assertions)]
            build_source: Some(value.source),
        })
    }
}

/// Builds a subtree from its [`BuildContext`](crate::BuildContext) alone.
///
/// Flutter's `Builder`: the child is rebuilt when this widget is replaced or
/// when an inherited value read through the context (for example with
/// [`BuildContext::depend_on`](crate::BuildContext::depend_on)) changes. Unlike
/// [`LayoutBuilder`], a change in incoming constraints does not rebuild it, so
/// a builder that only reads a theme costs nothing when its parent resizes.
#[derive(Clone)]
pub struct Builder {
    builder: Rc<crate::tree::LayoutBuilderCallback>,
    direction_requirement: Option<&'static crate::tree::DirectionRequirement>,
    #[cfg(debug_assertions)]
    source: &'static std::panic::Location<'static>,
}

impl Builder {
    /// Creates a Builder with a context builder closure.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(builder: impl for<'a> Fn(&crate::BuildContext<'a>) -> Widget + 'static) -> Self {
        Self {
            builder: Rc::new(move |context, _| builder(context)),
            direction_requirement: None,
            #[cfg(debug_assertions)]
            source: std::panic::Location::caller(),
        }
    }

    #[must_use]
    pub(crate) fn require_directionality(
        mut self,
        requirement: &'static crate::tree::DirectionRequirement,
    ) -> Self {
        self.direction_requirement = Some(requirement);
        self
    }
}

impl From<Builder> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: Builder) -> Self {
        Widget::from_kind(WidgetKind::LayoutBuilder {
            preview_layout: Default::default(),
            rebuild_when: None,
            builder: value.builder,
            environment: None,
            environment_boundary: false,
            revision: None,
            constraint_dependent: false,
            retained: None,
            static_child: None,
            direction_requirement: value.direction_requirement,
            #[cfg(debug_assertions)]
            build_source: Some(value.source),
        })
    }
}

fn intrinsic_step(step: f32) -> Option<f32> {
    debug_assert!(step >= 0., "intrinsic step must be nonnegative");
    Some(step)
}

/// Sizes its child to the child's intrinsic width.
#[derive(Clone, Debug, PartialEq, TypedBuilder)]
pub struct IntrinsicWidth {
    #[builder(default, setter(transform = |step: f32| intrinsic_step(step)))]
    step_width: Option<f32>,
    #[builder(default, setter(transform = |step: f32| intrinsic_step(step)))]
    step_height: Option<f32>,
    #[builder(default, setter(strip_option, into))]
    child: Option<Widget>,
}

impl Default for IntrinsicWidth {
    fn default() -> Self {
        Self::empty()
    }
}

impl IntrinsicWidth {
    /// Creates a childless render proxy. Its size uses the incoming minima.
    #[must_use]
    pub const fn empty() -> Self {
        Self {
            step_width: None,
            step_height: None,
            child: None,
        }
    }

    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            step_width: None,
            step_height: None,
            child: Some(child.into()),
        }
    }

    /// Optional step used to round the child's resolved width up.
    #[must_use]
    pub const fn width_step(&self) -> Option<f32> {
        self.step_width
    }

    /// Optional step used to round the child's resolved height up.
    #[must_use]
    pub const fn height_step(&self) -> Option<f32> {
        self.step_height
    }

    #[must_use]
    pub fn step_width(mut self, step: f32) -> Self {
        self.step_width = intrinsic_step(step);
        self
    }

    #[must_use]
    pub fn step_height(mut self, step: f32) -> Self {
        self.step_height = intrinsic_step(step);
        self
    }
}

impl From<IntrinsicWidth> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: IntrinsicWidth) -> Self {
        let positive_step = |step: Option<f32>| step.filter(|s| *s > 0. && s.is_finite());
        Widget::from_kind(WidgetKind::ProxyLayout {
            mode: ChildLayoutMode::IntrinsicWidth {
                step_width: positive_step(value.step_width),
                step_height: positive_step(value.step_height),
            },
            child: value.child,
        })
    }
}

/// Sizes its child to the child's intrinsic height.
#[derive(Clone, Debug, PartialEq, TypedBuilder)]
pub struct IntrinsicHeight {
    #[builder(default, setter(strip_option, into))]
    child: Option<Widget>,
}

impl Default for IntrinsicHeight {
    fn default() -> Self {
        Self::empty()
    }
}

impl IntrinsicHeight {
    /// Creates a childless render proxy. Its size uses the incoming minima.
    #[must_use]
    pub const fn empty() -> Self {
        Self { child: None }
    }

    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            child: Some(child.into()),
        }
    }
}

impl From<IntrinsicHeight> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: IntrinsicHeight) -> Self {
        Widget::from_kind(WidgetKind::ProxyLayout {
            mode: ChildLayoutMode::IntrinsicHeight,
            child: value.child,
        })
    }
}

/// Declares a child's maximum intrinsic size independently of its normal layout.
///
/// Use this for a custom component whose natural upper extents are fixed, but
/// which can choose a different size during layout. It does not constrain the
/// child or change its ordinary size, hit testing, or baseline. Intrinsic
/// width and height layout use the declared extents and still clamp the result
/// to the incoming constraints.
#[derive(Clone, Debug, PartialEq)]
pub struct MaxIntrinsicSize {
    maximum: Size,
    minimum: Option<Size>,
    child: Widget,
}

impl MaxIntrinsicSize {
    /// Creates an intrinsic measurement override.
    ///
    /// # Panics
    ///
    /// Panics if either extent is negative or not finite.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(maximum: Size, child: impl Into<Widget>) -> Self {
        assert!(
            maximum.width.is_finite()
                && maximum.height.is_finite()
                && maximum.width >= 0.
                && maximum.height >= 0.,
            "maximum intrinsic extents must be finite and nonnegative"
        );
        Self {
            maximum,
            minimum: None,
            child: child.into(),
        }
    }

    /// Also declares minimum intrinsic extents. Without this setting, the
    /// child's own minimum measurements are used, capped by the override.
    ///
    /// # Panics
    ///
    /// Panics if either extent is negative, not finite, or above its maximum.
    #[must_use]
    pub fn with_minimum(mut self, minimum: Size) -> Self {
        assert!(
            minimum.width >= 0.
                && minimum.height >= 0.
                && minimum.width <= self.maximum.width
                && minimum.height <= self.maximum.height,
            "minimum intrinsic extents must lie between zero and their maxima"
        );
        self.minimum = Some(minimum);
        self
    }
}

impl From<MaxIntrinsicSize> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: MaxIntrinsicSize) -> Self {
        Widget::from_kind(WidgetKind::ProxyLayout {
            mode: ChildLayoutMode::MaxIntrinsicSize {
                maximum: value.maximum,
                minimum: value.minimum,
            },
            child: Some(value.child),
        })
    }
}

/// A box with specified size that allows its child to overflow with alignment.
#[derive(Clone, Debug, PartialEq, TypedBuilder)]
pub struct SizedOverflowBox {
    size: Size,
    #[builder(default = crate::AlignmentGeometry::Physical(Alignment::CENTER), setter(into))]
    alignment: crate::AlignmentGeometry,
    #[builder(default, setter(strip_option, into))]
    child: Option<Widget>,
}

impl SizedOverflowBox {
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(size: Size, child: impl Into<Widget>) -> Self {
        Self::empty(size).child(child)
    }

    #[must_use]
    pub fn empty(size: Size) -> Self {
        Self {
            size,
            alignment: crate::AlignmentGeometry::Physical(Alignment::CENTER),
            child: None,
        }
    }

    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn child(mut self, child: impl Into<Widget>) -> Self {
        self.child = Some(child.into());
        self
    }

    #[must_use]
    pub fn alignment(mut self, alignment: impl Into<crate::AlignmentGeometry>) -> Self {
        self.alignment = alignment.into();
        self
    }
}

widget_from_kind!(SizedOverflowBox => SizedOverflow { size, alignment, child });

/// Built-in transforms, with stable diagnostic names independent of Rust
/// function addresses or compiler-generated closure names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConstraintsTransformPreset {
    Unmodified,
    Unconstrained,
    WidthUnconstrained,
    HeightUnconstrained,
    MaxWidthUnconstrained,
    MaxHeightUnconstrained,
    MaxUnconstrained,
}

impl ConstraintsTransformPreset {
    #[must_use]
    pub fn transform(self, constraints: Constraints) -> Constraints {
        match self {
            Self::Unmodified => ConstraintsTransformBox::unmodified(constraints),
            Self::Unconstrained => ConstraintsTransformBox::unconstrained(constraints),
            Self::WidthUnconstrained => ConstraintsTransformBox::width_unconstrained(constraints),
            Self::HeightUnconstrained => ConstraintsTransformBox::height_unconstrained(constraints),
            Self::MaxWidthUnconstrained => {
                ConstraintsTransformBox::max_width_unconstrained(constraints)
            }
            Self::MaxHeightUnconstrained => {
                ConstraintsTransformBox::max_height_unconstrained(constraints)
            }
            Self::MaxUnconstrained => ConstraintsTransformBox::max_unconstrained(constraints),
        }
    }

    const fn label(self) -> &'static str {
        match self {
            Self::Unmodified => "unmodified",
            Self::Unconstrained => "unconstrained",
            Self::WidthUnconstrained => "width constraints removed",
            Self::HeightUnconstrained => "height constraints removed",
            Self::MaxWidthUnconstrained => "maxWidth constraint removed",
            Self::MaxHeightUnconstrained => "maxHeight constraint removed",
            Self::MaxUnconstrained => "maxWidth & maxHeight constraints removed",
        }
    }
}

/// Transforms incoming layout constraints before passing them to its child.
#[derive(Clone)]
pub struct ConstraintsTransformBox {
    transform: ConstraintMapper,
    preset: Option<ConstraintsTransformPreset>,
    debug_transform_label: String,
    alignment: crate::AlignmentGeometry,
    text_direction: Option<TextDirection>,
    clip_behavior: Clip,
    child: Option<Widget>,
}

impl ConstraintsTransformBox {
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(
        transform: impl Fn(Constraints) -> Constraints + 'static,
        child: impl Into<Widget>,
    ) -> Self {
        Self::empty(transform).child(child)
    }

    /// Creates a proxy without a child. It takes the incoming smallest
    /// size and does not invoke the constraint transform until a child mounts.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn empty(transform: impl Fn(Constraints) -> Constraints + 'static) -> Self {
        Self::from_mapper(move |constraints| Ok(transform(constraints)))
    }

    /// Creates a childless box that uses a named built-in transform. Add a
    /// child with [`Self::child`].
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn from_preset(preset: ConstraintsTransformPreset) -> Self {
        let mut box_ = Self::empty(move |constraints| preset.transform(constraints));
        box_.preset = Some(preset);
        box_
    }

    /// Sets the displayed label without changing the actual transform.
    /// An empty string restores the built-in preset label, if any.
    #[must_use]
    pub fn debug_transform_label(mut self, label: impl Into<String>) -> Self {
        self.debug_transform_label = label.into();
        self
    }

    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn child(mut self, child: impl Into<Widget>) -> Self {
        self.child = Some(child.into());
        self
    }

    /// Transforms constraints through a fallible callback. Invalid output
    /// is reported by the retained layout pass, before laying out the child.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn try_new(
        transform: impl Fn(Constraints) -> Result<Constraints, ConstraintError> + 'static,
        child: impl Into<Widget>,
    ) -> Self {
        Self::from_mapper(transform).child(child)
    }

    #[cfg_attr(debug_assertions, track_caller)]
    fn from_mapper(
        transform: impl Fn(Constraints) -> Result<Constraints, ConstraintError> + 'static,
    ) -> Self {
        Self {
            transform: ConstraintMapper::new(transform),
            preset: None,
            debug_transform_label: String::new(),
            alignment: crate::AlignmentGeometry::Physical(Alignment::CENTER),
            text_direction: None,
            clip_behavior: Clip::None,
            child: None,
        }
    }

    #[must_use]
    pub const fn unmodified(constraints: Constraints) -> Constraints {
        constraints
    }

    #[must_use]
    pub fn unconstrained(_: Constraints) -> Constraints {
        Constraints::default()
    }

    #[must_use]
    pub fn width_unconstrained(constraints: Constraints) -> Constraints {
        Constraints::new(
            0.,
            f32::INFINITY,
            constraints.min_height(),
            constraints.max_height(),
        )
    }

    #[must_use]
    pub fn height_unconstrained(constraints: Constraints) -> Constraints {
        Constraints::new(
            constraints.min_width(),
            constraints.max_width(),
            0.,
            f32::INFINITY,
        )
    }

    #[must_use]
    pub fn max_width_unconstrained(constraints: Constraints) -> Constraints {
        Constraints::new(
            constraints.min_width(),
            f32::INFINITY,
            constraints.min_height(),
            constraints.max_height(),
        )
    }

    #[must_use]
    pub fn max_height_unconstrained(constraints: Constraints) -> Constraints {
        Constraints::new(
            constraints.min_width(),
            constraints.max_width(),
            constraints.min_height(),
            f32::INFINITY,
        )
    }

    #[must_use]
    pub fn max_unconstrained(constraints: Constraints) -> Constraints {
        Constraints::new(
            constraints.min_width(),
            f32::INFINITY,
            constraints.min_height(),
            f32::INFINITY,
        )
    }

    #[must_use]
    pub fn alignment(mut self, alignment: impl Into<crate::AlignmentGeometry>) -> Self {
        self.alignment = alignment.into();
        self
    }

    /// Overrides the direction used to resolve logical alignment.
    #[must_use]
    pub fn text_direction(mut self, direction: TextDirection) -> Self {
        self.text_direction = Some(direction);
        self
    }

    #[must_use]
    pub fn clip_behavior(mut self, clip: Clip) -> Self {
        self.clip_behavior = clip;
        self
    }
}

impl fmt::Display for ConstraintsTransformBox {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ConstraintsTransformBox(alignment: {}", self.alignment)?;
        if let Some(direction) = self.text_direction {
            let direction = match direction {
                TextDirection::Ltr => "ltr",
                TextDirection::Rtl => "rtl",
            };
            write!(f, ", textDirection: {direction}")?;
        }
        let label = if self.debug_transform_label.is_empty() {
            self.preset.map(ConstraintsTransformPreset::label)
        } else {
            Some(self.debug_transform_label.as_str())
        };
        if let Some(label) = label {
            write!(f, ", constraints transform: {label}")?;
        }
        f.write_str(")")
    }
}

impl From<ConstraintsTransformBox> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: ConstraintsTransformBox) -> Self {
        Widget::from_kind(WidgetKind::Unconstrained {
            constrained_axis: None,
            alignment: value.alignment,
            text_direction: value.text_direction,
            transform: Some(value.transform),
            clip_behavior: value.clip_behavior,
            child: value.child,
        })
    }
}

/// Informs parent of preferred size.
#[derive(Clone, Debug, PartialEq, TypedBuilder)]
pub struct PreferredSize {
    preferred_size: Size,
    #[builder(setter(into))]
    child: Widget,
}

impl PreferredSize {
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(preferred_size: Size, child: impl Into<Widget>) -> Self {
        Self {
            preferred_size,
            child: child.into(),
        }
    }

    #[must_use]
    pub fn preferred_size(&self) -> Size {
        self.preferred_size
    }
}

impl From<PreferredSize> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: PreferredSize) -> Self {
        ConstrainedBox::new(
            Constraints::new(
                value.preferred_size.width,
                value.preferred_size.width,
                value.preferred_size.height,
                value.preferred_size.height,
            ),
            value.child,
        )
        .into()
    }
}
