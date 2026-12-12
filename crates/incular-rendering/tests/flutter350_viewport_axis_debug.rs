use incular_config::{Axis, Constraints};
use incular_rendering::{ViewportConstraintError, debug_check_has_bounded_axis};

fn with_maximum(width: f32, height: f32) -> Constraints {
    Constraints::new(0., width, 0., height)
}

#[test]
fn both_unbounded_dimensions_report_the_scroll_axis_first() {
    let unbounded = with_maximum(f32::INFINITY, f32::INFINITY);
    for (axis, headline, alternative) in [
        (
            Axis::Vertical,
            "Vertical viewport was given unbounded height.",
            "Column or Wrap",
        ),
        (
            Axis::Horizontal,
            "Horizontal viewport was given unbounded width.",
            "Row or Wrap",
        ),
    ] {
        if cfg!(debug_assertions) {
            let error = debug_check_has_bounded_axis(axis, unbounded).unwrap_err();
            assert_eq!(error.scroll_axis, axis);
            assert_eq!(error.unbounded_axis, axis);
            let text = error.to_string();
            assert_eq!(text.lines().next(), Some(headline));
            assert!(text.contains(alternative));
            assert!(text.contains("CustomScrollView"));
        } else {
            assert!(debug_check_has_bounded_axis(axis, unbounded).is_ok());
        }
    }
}

#[test]
fn constraints_check_applies_the_correct_main_and_cross_axis_rules() {
    let finite = with_maximum(400., 300.);
    for (axis, cross_axis, main_only, cross_only) in [
        (
            Axis::Horizontal,
            Axis::Vertical,
            with_maximum(f32::INFINITY, 300.),
            with_maximum(400., f32::INFINITY),
        ),
        (
            Axis::Vertical,
            Axis::Horizontal,
            with_maximum(400., f32::INFINITY),
            with_maximum(f32::INFINITY, 300.),
        ),
    ] {
        assert!(debug_check_has_bounded_axis(axis, finite).is_ok());
        assert!(ViewportConstraintError::check(axis, main_only, true).is_ok());
        assert_eq!(
            ViewportConstraintError::check(axis, main_only, false)
                .unwrap_err()
                .unbounded_axis,
            axis,
        );
        for shrink in [false, true] {
            let error = ViewportConstraintError::check(axis, cross_only, shrink).unwrap_err();
            assert_eq!(error.unbounded_axis, cross_axis);
            assert!(error.to_string().contains("expand in the cross axis"));
            assert_eq!(error.to_string().contains("shrinkwrapping"), shrink);
        }
    }
}
