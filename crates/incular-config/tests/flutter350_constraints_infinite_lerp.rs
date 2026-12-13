//! Flutter 3.50.0 box-constraint interpolation at the finite layout boundary.

use incular_config::{ConstraintError, Constraints};
use incular_core::Lerp;

#[test]
fn matching_unbounded_maxima_preserve_infinity_and_interpolate_other_bounds() {
    let horizontal = Constraints::new(0., f32::INFINITY, 10., 20.);
    let later_horizontal = Constraints::new(0., f32::INFINITY, 20., 30.);
    let mixed_horizontal = Constraints::new(0., f32::INFINITY, 15., 25.);
    assert_eq!(horizontal.lerp(&later_horizontal, 0.5), mixed_horizontal);
    assert_eq!(
        horizontal.try_lerp(later_horizontal, 0.5),
        Ok(mixed_horizontal)
    );

    let vertical = Constraints::new(10., 20., 0., f32::INFINITY);
    let later_vertical = Constraints::new(20., 30., 0., f32::INFINITY);
    let mixed_vertical = Constraints::new(15., 25., 0., f32::INFINITY);
    assert_eq!(vertical.lerp(&later_vertical, 0.5), mixed_vertical);
    assert_eq!(vertical.try_lerp(later_vertical, 0.5), Ok(mixed_vertical));
}

#[test]
fn checked_interpolation_rejects_dimension_changes_without_ever_poisoning_layout() {
    let either = Constraints::default();
    let height = Constraints::new(20., 30., 0., f32::INFINITY);
    let width = Constraints::new(0., f32::INFINITY, 20., 30.);

    for (begin, end) in [(either, height), (either, width), (height, width)] {
        assert_eq!(begin.try_lerp(end, 0.5), Err(ConstraintError::Invalid));
        assert_eq!(end.try_lerp(begin, 0.5), Err(ConstraintError::Invalid));
        assert_eq!(begin.lerp(&end, 0.49), begin);
        assert_eq!(begin.lerp(&end, 0.5), end);
    }
}

#[test]
fn raw_interpolation_retains_an_exact_tight_infinite_width() {
    use incular_config::ViewConstraints;
    const INF: f32 = f32::INFINITY;
    let a = ViewConstraints::new(INF, INF, 10., 20.);
    let b = ViewConstraints::new(INF, INF, 20., 30.);
    let expected = ViewConstraints::new(INF, INF, 15., 25.);
    let midpoint = a.try_lerp(b, 0.5).unwrap();
    assert_eq!(midpoint, expected);
    assert!(midpoint.is_normalized());
    assert_eq!(
        Constraints::try_from(midpoint),
        Err(ConstraintError::Invalid)
    );

    let zero_height = ViewConstraints::new(INF, INF, 0., 0.);
    assert_eq!(a.try_lerp(zero_height, 2.), Ok(zero_height));
}

#[test]
fn raw_interpolation_retains_an_exact_tight_infinite_height() {
    use incular_config::ViewConstraints;
    const INF: f32 = f32::INFINITY;
    let a = ViewConstraints::new(10., 20., INF, INF);
    let b = ViewConstraints::new(20., 30., INF, INF);
    let midpoint = a.try_lerp(b, 0.5).unwrap();
    assert_eq!(midpoint, ViewConstraints::new(15., 25., INF, INF));
    assert!(midpoint.is_normalized());
    assert_eq!(
        Constraints::try_from(midpoint),
        Err(ConstraintError::Invalid)
    );
}

#[test]
fn raw_interpolation_rejects_finite_and_infinite_bound_pairs() {
    use incular_config::ViewConstraints;
    const INF: f32 = f32::INFINITY;
    let both = ViewConstraints::new(INF, INF, INF, INF);
    let height = ViewConstraints::new(20., 30., INF, INF);
    let width = ViewConstraints::new(INF, INF, 20., 30.);
    for (a, b) in [(both, height), (both, width), (height, width)] {
        assert_eq!(a.try_lerp(b, 0.5), Err(ConstraintError::Invalid));
        assert_eq!(b.try_lerp(a, 0.5), Err(ConstraintError::Invalid));
    }

    // Also reject the less obvious mismatch of a minimum when both
    // maxima are infinite, without rejecting a legal unbounded interval.
    let loose_width = ViewConstraints::new(0., INF, 20., 30.);
    assert_eq!(
        width.try_lerp(loose_width, 0.5),
        Err(ConstraintError::Invalid)
    );
    assert!(Constraints::try_from(loose_width).is_ok());
}

#[test]
fn raw_lerp_rejects_invalid_data_and_never_promotes_finite_overflow_to_infinity() {
    use incular_config::ViewConstraints;
    let base = ViewConstraints::new(0., 10., 0., 20.);
    for bad in [
        ViewConstraints::new(f32::NAN, 10., 0., 20.),
        ViewConstraints::new(0., f32::NEG_INFINITY, 0., 20.),
        ViewConstraints::new(7., 5., 0., 20.),
    ] {
        assert!(!bad.is_normalized());
        assert_eq!(base.try_lerp(bad, 0.5), Err(ConstraintError::Invalid));
        assert_eq!(bad.try_lerp(base, 0.5), Err(ConstraintError::Invalid));
    }
    for t in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert_eq!(base.try_lerp(base, t), Err(ConstraintError::Invalid));
    }
    let huge = ViewConstraints::new(0., f32::MAX, 0., 20.);
    assert_eq!(base.try_lerp(huge, 2.), Err(ConstraintError::Invalid));
}
