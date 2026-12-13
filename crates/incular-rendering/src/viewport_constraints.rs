//! Diagnostics shared by viewport layout and callers doing preflight checks.

use std::fmt;

use incular_config::{Axis, Constraints};

/// Which unbounded dimension prevented the viewport from being laid out.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ViewportConstraintError {
    /// The viewport's scrolling direction.
    pub scroll_axis: Axis,
    /// The dimension with no finite upper bound.
    pub unbounded_axis: Axis,
    /// Whether the viewport only expands along the cross axis.
    pub shrink_wrap: bool,
}

impl ViewportConstraintError {
    /// Tests the geometry before either dry or actual layout. An expanding
    /// viewport needs both dimensions; a shrink-wrapping viewport needs only
    /// a bounded cross axis. If both are required, diagnose the main axis first.
    pub fn check(axis: Axis, constraints: Constraints, shrink_wrap: bool) -> Result<(), Self> {
        let bounded = |dimension| match dimension {
            Axis::Horizontal => constraints.is_width_bounded(),
            Axis::Vertical => constraints.is_height_bounded(),
        };
        let unbounded_axis = if !shrink_wrap && !bounded(axis) {
            axis
        } else if !bounded(other_axis(axis)) {
            other_axis(axis)
        } else {
            return Ok(());
        };
        Err(Self {
            scroll_axis: axis,
            unbounded_axis,
            shrink_wrap,
        })
    }
}

const fn other_axis(axis: Axis) -> Axis {
    match axis {
        Axis::Horizontal => Axis::Vertical,
        Axis::Vertical => Axis::Horizontal,
    }
}

impl fmt::Display for ViewportConstraintError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (title, direction, flex) = match self.scroll_axis {
            Axis::Horizontal => ("Horizontal", "horizontal", "Row"),
            Axis::Vertical => ("Vertical", "vertical", "Column"),
        };
        let (dimension, space) = match self.unbounded_axis {
            Axis::Horizontal => ("width", "horizontal"),
            Axis::Vertical => ("height", "vertical"),
        };
        writeln!(f, "{title} viewport was given unbounded {dimension}.")?;
        if self.scroll_axis == self.unbounded_axis {
            write!(
                f,
                "Viewports expand in the scrolling direction to fill their container. In this case, \
                 a {direction} viewport was given an unlimited amount of {space} space in which to \
                 expand. This situation typically happens when a scrollable widget is nested inside \
                 another scrollable widget.\n\nIf this widget is always nested in a scrollable widget \
                 there is no need to use a viewport because there will always be enough {space} space \
                 for the children. In this case, consider using a {flex} or Wrap instead. Otherwise, \
                 consider using a CustomScrollView to concatenate arbitrary slivers into a single \
                 scrollable."
            )
        } else {
            let shrinking = if self.shrink_wrap {
                " shrinkwrapping"
            } else {
                ""
            };
            write!(
                f,
                "Viewports expand in the cross axis to fill their container and constrain their \
                 children to match their extent in the cross axis. In this case, a {direction}{shrinking} \
                 viewport was given an unlimited amount of {space} space in which to expand."
            )
        }
    }
}

impl std::error::Error for ViewportConstraintError {}

/// Checks the constraints of an expanding viewport in debug builds.
/// Like Flutter's assertion, this check is disabled in release builds.
pub fn debug_check_has_bounded_axis(
    axis: Axis,
    constraints: Constraints,
) -> Result<(), ViewportConstraintError> {
    if cfg!(debug_assertions) {
        ViewportConstraintError::check(axis, constraints, false)
    } else {
        Ok(())
    }
}
