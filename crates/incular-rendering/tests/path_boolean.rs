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

fn push_rect(builder: &mut incular_rendering::PathBuilder, l: f32, t: f32, r: f32, b: f32) {
    builder
        .move_to(Offset::new(l, t))
        .line_to(Offset::new(r, t))
        .line_to(Offset::new(r, b))
        .line_to(Offset::new(l, b))
        .close();
}

#[test]
fn each_operand_applies_its_own_fill_rule_even_with_identical_commands() {
    let mut paths = Path::builder();
    push_rect(&mut paths, 4., 4., 44., 44.);
    push_rect(&mut paths, 14., 14., 34., 34.);
    let first = paths.build();
    let second = first.clone().with_fill_rule(FillRule::EvenOdd);
    let center = Offset::new(24., 24.);
    let shell = Offset::new(10., 24.);
    assert_eq!(
        first.id(),
        second.id(),
        "fill rules do not reintern geometry"
    );
    assert!(first.contains_filled(center));
    assert!(!second.contains_filled(center));
    assert!(first.contains_filled(shell));
    assert!(second.contains_filled(shell));

    for (operation, expected) in [
        (PathOperation::Difference, [true, false]),
        (PathOperation::ReverseDifference, [false, false]),
        (PathOperation::Intersect, [false, true]),
        (PathOperation::Union, [true, true]),
        (PathOperation::Xor, [true, false]),
    ] {
        let output = Path::combine(operation, &first, &second).unwrap();
        assert_eq!(
            [center, shell].map(|p| output.contains_filled(p)),
            expected,
            "{operation:?}"
        );
    }
    let first = first.with_fill_rule(FillRule::EvenOdd);
    let both_odd = Path::combine(PathOperation::Union, &first, &second).unwrap();
    assert!(!both_odd.contains_filled(center));
    assert!(both_odd.contains_filled(shell));

    let shifted = first.transformed(incular_core::Transform::translation(Offset::new(5., 7.)));
    assert_eq!(shifted.fill_rule(), FillRule::EvenOdd);
    assert!(!shifted.contains_filled(Offset::new(29., 31.)));
}

#[test]
fn a_disjoint_operation_resolves_overlap_inside_the_subject() {
    let mut paths = Path::builder();
    push_rect(&mut paths, 4., 4., 32., 28.);
    push_rect(&mut paths, 20., 4., 48., 28.);
    let first = paths.build();
    let second = rectangle(52., 4., 60., 28., true);
    let output = Path::combine(PathOperation::Difference, &first, &second).unwrap();
    assert!(output.contains_filled(Offset::new(26., 16.)));
    assert!(!output.contains_filled(Offset::new(56., 16.)));
    let contours = output
        .bez_path()
        .elements()
        .iter()
        .filter(|element| matches!(element, PathEl::MoveTo(_)))
        .count();
    assert_eq!(contours, 1, "the filled shape has one strokable outline");
}
