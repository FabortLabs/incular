use incular_core::Offset;
use incular_rendering::{FillRule, Path, PathOperation};
use kurbo::PathEl;

fn rectangle(x0: f32, y0: f32, x1: f32, y1: f32, close: bool) -> Path {
    let mut path = Path::builder();
    path.move_to(Offset::new(x0, y0))
        .line_to(Offset::new(x1, y0))
        .line_to(Offset::new(x1, y1))
        .line_to(Offset::new(x0, y1));
    if close {
        path.close();
    }
    path.build()
}

#[test]
fn every_boolean_operation_has_the_expected_filled_regions() {
    let first = rectangle(0., 0., 30., 20., false);
    let second = rectangle(15., 0., 45., 20., true);
    for (operation, expected) in [
        (PathOperation::Difference, [true, false, false, false]),
        (
            PathOperation::ReverseDifference,
            [false, false, true, false],
        ),
        (PathOperation::Intersect, [false, true, false, false]),
        (PathOperation::Union, [true, true, true, false]),
        (PathOperation::Xor, [true, false, true, false]),
    ] {
        let result = Path::combine(operation, &first, &second).unwrap();
        let actual =
            [5., 20., 40., 50.].map(|x| result.contains(Offset::new(x, 10.), FillRule::NonZero));
        assert_eq!(actual, expected, "{operation:?}");
    }
}

#[test]
fn a_cut_through_a_quadratic_keeps_the_curve_in_the_result() {
    let mut host = Path::builder();
    host.move_to(Offset::new(0., 0.))
        .quadratic_to(Offset::new(50., -60.), Offset::new(100., 0.))
        .line_to(Offset::new(100., 50.))
        .line_to(Offset::new(0., 50.))
        .close();
    let host = host.build();
    let cutter = rectangle(30., -60., 70., 10., true);
    let result = Path::combine(PathOperation::Difference, &host, &cutter).unwrap();
    let curves = result
        .bez_path()
        .elements()
        .iter()
        .filter(|element| matches!(element, PathEl::QuadTo(..) | PathEl::CurveTo(..)))
        .count();
    assert_eq!(
        curves, 2,
        "the intersection splits the curve instead of flattening it"
    );
    for (point, filled) in [
        (Offset::new(10., 0.), true),
        (Offset::new(50., 0.), false),
        (Offset::new(70.5, 0.), true),
        (Offset::new(50., 11.), true),
    ] {
        assert_eq!(result.contains(point, FillRule::NonZero), filled);
    }
}

#[test]
fn a_disjoint_cutout_preserves_the_original_retained_path() {
    let first = rectangle(0., 0., 10., 10., true);
    let second = rectangle(20., 4., 30., 6., true);
    assert_eq!(
        Path::combine(PathOperation::Difference, &first, &second)
            .unwrap()
            .id(),
        first.id(),
    );
}

#[test]
fn an_open_disjoint_operand_still_returns_a_closed_filled_boundary() {
    let first = rectangle(0., 0., 10., 10., false);
    let second = rectangle(20., 0., 30., 10., true);
    let result = Path::combine(PathOperation::Difference, &first, &second).unwrap();
    assert!(matches!(
        result.bez_path().elements().last(),
        Some(PathEl::ClosePath)
    ));
    assert!(result.contains(Offset::new(5., 5.), FillRule::NonZero));
    assert!(!result.contains(Offset::new(25., 5.), FillRule::NonZero));
}

#[test]
fn nonfinite_paths_fail_instead_of_leaking_unusable_draw_commands() {
    let first = rectangle(0., 0., 10., 10., true);
    let mut invalid = Path::builder();
    invalid
        .move_to(Offset::new(f32::NAN, 0.))
        .line_to(Offset::new(0., 0.));
    assert_eq!(
        Path::combine(PathOperation::Difference, &first, &invalid.build()),
        Err(incular_rendering::PathBooleanError::InvalidInput),
    );
}

#[test]
fn adjacent_filled_shapes_do_not_leave_a_strokable_seam() {
    let first = rectangle(0., 0., 10., 10., true);
    let second = rectangle(10., 0., 20., 10., true);
    for operation in [PathOperation::Union, PathOperation::Xor] {
        let result = Path::combine(operation, &first, &second).unwrap();
        let contours = result
            .bez_path()
            .elements()
            .iter()
            .filter(|element| matches!(element, PathEl::MoveTo(_)))
            .count();
        assert_eq!(contours, 1, "{operation:?}");
        assert!(result.contains(Offset::new(10., 5.), FillRule::NonZero));
    }
}
