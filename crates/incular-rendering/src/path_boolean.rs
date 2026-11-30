//! Curve-preserving Boolean operations on retained paths.

use i_curve::{
    CurveResource, FillRule as CurveFillRule, FloatCurveOverlay, FloatCurvePath, FloatCurveSegment,
    FloatCurveShape, OverlayRule,
};
use kurbo::{BezPath, PathEl, Point, Shape};

use crate::{FillRule, Path};

/// How two filled path regions are combined.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathOperation {
    Difference,
    Intersect,
    Union,
    Xor,
    ReverseDifference,
}

/// The paths could not be combined into usable vector geometry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathBooleanError {
    InvalidInput,
    CoordinateRange,
    UnsupportedOutputSegment,
}

impl std::fmt::Display for PathBooleanError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::InvalidInput => "path has invalid curve geometry",
            Self::CoordinateRange => "path coordinates are outside the Boolean operation's range",
            Self::UnsupportedOutputSegment => {
                "path Boolean operation returned an unsupported segment"
            }
        })
    }
}

impl std::error::Error for PathBooleanError {}

type CurvePoint = [f64; 2];
type CurveShape = FloatCurveShape<CurvePoint>;
type Curve = FloatCurveSegment<CurvePoint>;

impl Path {
    /// Combines regions using the fill rule of each operand. Subpaths close
    /// implicitly for filling. The result has non-overlapping boundaries
    /// (including clipped Béziers) and uses the default nonzero fill rule.
    pub fn combine(
        operation: PathOperation,
        first: &Self,
        second: &Self,
    ) -> Result<Self, PathBooleanError> {
        if operation == PathOperation::ReverseDifference {
            return Self::combine(PathOperation::Difference, second, first);
        }
        if !first.bez_path().is_finite() || !second.bez_path().is_finite() {
            return Err(PathBooleanError::InvalidInput);
        }
        let empty = || Self::from_bez_path(BezPath::new());

        // Test the curves' double-precision bounds, including shared edges.
        // A union of adjacent shapes must remove their coincident seam,
        // not blindly append two independent outlines that can be stroked.
        let a = first.bez_path().bounding_box();
        let b = second.bez_path().bounding_box();
        let overlap = a.x0 <= b.x1 && b.x0 <= a.x1 && a.y0 <= b.y1 && b.y0 <= a.y1;
        if first == second && matches!(operation, PathOperation::Difference | PathOperation::Xor) {
            return Ok(empty());
        }
        if !overlap {
            return match operation {
                PathOperation::Difference => resolved_fill_outline(first),
                PathOperation::Intersect => Ok(empty()),
                PathOperation::Union | PathOperation::Xor => {
                    let mut path = resolved_fill_outline(first)?.bez_path().clone();
                    path.extend(
                        resolved_fill_outline(second)?
                            .bez_path()
                            .elements()
                            .iter()
                            .copied(),
                    );
                    Ok(Self::from_bez_path(path))
                }
                PathOperation::ReverseDifference => unreachable!("operands already swapped"),
            };
        }

        let first_shape = curve_shape(first.bez_path())?;
        let second_shape = curve_shape(second.bez_path())?;
        let (Some(subject), Some(clip)) = (first_shape.as_ref(), second_shape.as_ref()) else {
            return match operation {
                PathOperation::Intersect => Ok(empty()),
                PathOperation::Difference if first_shape.is_none() => Ok(empty()),
                PathOperation::Difference => resolved_fill_outline(first),
                PathOperation::Union | PathOperation::Xor => {
                    if first_shape.is_some() {
                        resolved_fill_outline(first)
                    } else {
                        resolved_fill_outline(second)
                    }
                }
                PathOperation::ReverseDifference => unreachable!("operands already swapped"),
            };
        };
        let rule = match operation {
            PathOperation::Difference => OverlayRule::Difference,
            PathOperation::Intersect => OverlayRule::Intersect,
            PathOperation::Union => OverlayRule::Union,
            PathOperation::Xor => OverlayRule::Xor,
            PathOperation::ReverseDifference => unreachable!("operands already swapped"),
        };
        match (first.fill_rule(), second.fill_rule()) {
            (FillRule::EvenOdd, FillRule::EvenOdd) => {
                combine_outlines(subject, clip, rule, CurveFillRule::EvenOdd)
            }
            (FillRule::NonZero, FillRule::NonZero) => {
                combine_outlines(subject, clip, rule, CurveFillRule::NonZero)
            }
            // iCurve applies one rule to both inputs. Resolve only the
            // parity-filled operand first, yielding oriented, nonzero
            // contours for the shared second pass.
            (FillRule::EvenOdd, FillRule::NonZero) => {
                let normalized = resolve_shape(subject, CurveFillRule::EvenOdd)?;
                combine_outlines(&normalized, clip, rule, CurveFillRule::NonZero)
            }
            (FillRule::NonZero, FillRule::EvenOdd) => {
                let normalized = resolve_shape(clip, CurveFillRule::EvenOdd)?;
                combine_outlines(subject, &normalized, rule, CurveFillRule::NonZero)
            }
        }
    }
}

fn combine_outlines(
    subject: &(impl CurveResource<CurvePoint> + ?Sized),
    clip: &(impl CurveResource<CurvePoint> + ?Sized),
    operation: OverlayRule,
    fill_rule: CurveFillRule,
) -> Result<Path, PathBooleanError> {
    let overlay = FloatCurveOverlay::<CurvePoint, i64>::try_new(subject, clip)
        .map_err(|_| PathBooleanError::CoordinateRange)?;
    curve_result(overlay.overlay(operation, fill_rule)).map(Path::from_bez_path)
}

fn resolve_shape(
    shape: &CurveShape,
    fill_rule: CurveFillRule,
) -> Result<Vec<CurveShape>, PathBooleanError> {
    let overlay = FloatCurveOverlay::<CurvePoint, i64>::try_from_subject(shape)
        .map_err(|_| PathBooleanError::CoordinateRange)?;
    Ok(overlay.resolve_subject(fill_rule))
}

fn resolved_fill_outline(path: &Path) -> Result<Path, PathBooleanError> {
    // A proven single rectangle has no internal edges, and its region is
    // independent of the fill rule. Preserve the retained geometry identity.
    if path.closed_rectangle_corners().is_some() {
        return Ok(path.clone().with_fill_rule(FillRule::NonZero));
    }
    let Some(shape) = curve_shape(path.bez_path())? else {
        return Ok(Path::default());
    };
    let rule = match path.fill_rule() {
        FillRule::EvenOdd => CurveFillRule::EvenOdd,
        FillRule::NonZero => CurveFillRule::NonZero,
    };
    curve_result(resolve_shape(&shape, rule)?).map(Path::from_bez_path)
}

fn curve_shape(path: &BezPath) -> Result<Option<CurveShape>, PathBooleanError> {
    fn close(
        start: Option<CurvePoint>,
        segments: &mut Vec<Curve>,
        contours: &mut Vec<FloatCurvePath<CurvePoint>>,
    ) -> Result<(), PathBooleanError> {
        let Some(last) = segments.last() else {
            return Ok(());
        };
        let start = start.ok_or(PathBooleanError::InvalidInput)?;
        if last.end_point() != start {
            segments.push(Curve::Line { to: start });
        }
        contours.push(
            FloatCurvePath::try_new(start, std::mem::take(segments))
                .map_err(|_| PathBooleanError::InvalidInput)?,
        );
        Ok(())
    }

    let mut start = None;
    let mut segments = Vec::new();
    let mut contours = Vec::new();
    let point = |p: Point| [p.x, p.y];
    for element in path.elements() {
        match *element {
            PathEl::MoveTo(p) => {
                close(start, &mut segments, &mut contours)?;
                start = Some(point(p));
            }
            PathEl::LineTo(p) => segments.push(Curve::Line { to: point(p) }),
            PathEl::QuadTo(control, p) => segments.push(Curve::Quad {
                ctrl: point(control),
                to: point(p),
            }),
            PathEl::CurveTo(c0, c1, p) => segments.push(Curve::Cubic {
                ctrl0: point(c0),
                ctrl1: point(c1),
                to: point(p),
            }),
            PathEl::ClosePath => close(start, &mut segments, &mut contours)?,
        }
    }
    close(start, &mut segments, &mut contours)?;
    if contours.is_empty() {
        return Ok(None);
    }
    CurveShape::try_new(contours)
        .map(Some)
        .map_err(|_| PathBooleanError::InvalidInput)
}

fn curve_result(shapes: Vec<CurveShape>) -> Result<BezPath, PathBooleanError> {
    let point = |p: CurvePoint| Point::new(p[0], p[1]);
    let mut path = BezPath::new();
    for contour in shapes.into_iter().flat_map(CurveShape::into_contours) {
        let start = contour.start();
        let segments = contour.segments();
        path.move_to(point(start));
        for (i, segment) in segments.iter().enumerate() {
            match *segment {
                Curve::Line { to } if i + 1 == segments.len() && to == start => {}
                Curve::Line { to } => path.line_to(point(to)),
                Curve::Quad { ctrl, to } => path.quad_to(point(ctrl), point(to)),
                Curve::Cubic { ctrl0, ctrl1, to } => {
                    path.curve_to(point(ctrl0), point(ctrl1), point(to));
                }
                // The input ABI has no native rational arc segment, and
                // iCurve preserves the segment types it is given.
                Curve::Arc { .. } => return Err(PathBooleanError::UnsupportedOutputSegment),
            }
        }
        path.close_path();
    }
    Ok(path)
}
