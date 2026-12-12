use std::borrow::Cow;

use incular_config::{Constraints, ViewConstraints};

#[test]
fn displays_the_pinned_bound_descriptions_without_admitting_invalid_layout() {
    let biggest = ViewConstraints::new(f32::INFINITY, f32::INFINITY, f32::INFINITY, f32::INFINITY);
    assert_eq!(biggest.to_string(), "BoxConstraints(biggest)");
    assert!(Constraints::try_from(biggest).is_err());
    assert_eq!(
        Constraints::default().to_string(),
        "BoxConstraints(unconstrained)"
    );
    assert_eq!(
        Constraints::new(50., 50., 0., f32::INFINITY).to_string(),
        "BoxConstraints(w=50.0, 0.0<=h<=Infinity)"
    );
    assert_eq!(
        ViewConstraints::new(8., 4., 0., 20.).to_string(),
        "BoxConstraints(8.0<=w<=4.0, 0.0<=h<=20.0; NOT NORMALIZED)"
    );
    assert_eq!(
        Constraints::new(1.25, 1.25, 2.25, 2.25).to_string(),
        "BoxConstraints(w=1.3, h=2.3)"
    );
}

#[test]
fn absent_or_identical_endpoints_do_not_allocate_a_new_constraint() {
    assert!(Constraints::lerp_ref(None, None, 0.).is_none());
    let original = Constraints::default();
    let Some(Cow::Borrowed(value)) = Constraints::lerp_ref(Some(&original), Some(&original), 0.5)
    else {
        panic!("identical endpoints should be borrowed");
    };
    assert!(std::ptr::eq(&original, value));
    let equal = Box::new(original);
    let Some(Cow::Owned(value)) = Constraints::lerp_ref(Some(&original), Some(&equal), 0.5) else {
        panic!("equal but distinct endpoints are not identical");
    };
    assert_eq!(value, original);
}

#[test]
fn raw_box_validation_lists_every_nan_bound_in_flutter_order() {
    let nan = f32::NAN;
    let inf = f32::INFINITY;
    let expected = [
        (
            ViewConstraints::new(nan, nan, 2., nan),
            "BoxConstraints has NaN values in minWidth, maxWidth, and maxHeight.\nThe offending constraints were:\n  BoxConstraints(NaN<=w<=NaN, 2.0<=h<=NaN; NOT NORMALIZED)",
        ),
        (
            ViewConstraints::new(0., inf, nan, inf),
            "BoxConstraints has a NaN value in minHeight.\nThe offending constraints were:\n  BoxConstraints(0.0<=w<=Infinity, NaN<=h<=Infinity; NOT NORMALIZED)",
        ),
        (
            ViewConstraints::new(0., nan, nan, inf),
            "BoxConstraints has NaN values in maxWidth and minHeight.\nThe offending constraints were:\n  BoxConstraints(0.0<=w<=NaN, NaN<=h<=Infinity; NOT NORMALIZED)",
        ),
    ];
    for (raw, diagnostic) in expected {
        assert_eq!(raw.validate().unwrap_err().to_string(), diagnostic);
        assert_eq!(
            raw.validate_for_layout().unwrap_err().to_string(),
            diagnostic
        );
        assert!(Constraints::try_from(raw).is_err());
    }
}

#[test]
fn raw_validation_separates_negative_inverted_and_applied_infinite_bounds() {
    let inf = f32::INFINITY;
    let nan = f32::NAN;
    for (raw, summary) in [
        (
            ViewConstraints::new(-1., -2., -3., nan),
            "BoxConstraints has a NaN value in maxHeight.",
        ),
        (
            ViewConstraints::new(-1., -2., -3., -4.),
            "BoxConstraints has both a negative minimum width and a negative minimum height.",
        ),
        (
            ViewConstraints::new(-1., -2., 2., 1.),
            "BoxConstraints has a negative minimum width.",
        ),
        (
            ViewConstraints::new(2., 1., -1., -2.),
            "BoxConstraints has a negative minimum height.",
        ),
        (
            ViewConstraints::new(2., 1., 4., 3.),
            "BoxConstraints has both width and height constraints non-normalized.",
        ),
        (
            ViewConstraints::new(2., 1., 3., 4.),
            "BoxConstraints has non-normalized width constraints.",
        ),
        (
            ViewConstraints::new(1., 2., 4., 3.),
            "BoxConstraints has non-normalized height constraints.",
        ),
    ] {
        assert_eq!(
            raw.validate().unwrap_err().to_string().lines().next(),
            Some(summary)
        );
    }
    let unconstrained = ViewConstraints::default();
    assert!(unconstrained.validate().is_ok());
    assert!(unconstrained.validate_for_layout().is_ok());
    for (raw, summary) in [
        (
            ViewConstraints::new(inf, inf, 0., inf),
            "BoxConstraints forces an infinite width.",
        ),
        (
            ViewConstraints::new(0., inf, inf, inf),
            "BoxConstraints forces an infinite height.",
        ),
        (
            ViewConstraints::new(inf, inf, inf, inf),
            "BoxConstraints forces an infinite width and infinite height.",
        ),
    ] {
        assert!(raw.validate().is_ok());
        assert_eq!(
            raw.validate_for_layout()
                .unwrap_err()
                .to_string()
                .lines()
                .next(),
            Some(summary)
        );
        assert!(Constraints::try_from(raw).is_err());
    }
}

#[test]
#[should_panic(expected = "BoxConstraints has NaN values in maxWidth and minHeight.")]
fn infallible_constructor_includes_the_bounds_that_failed_admission() {
    let _ = Constraints::new(0., f32::NAN, f32::NAN, f32::INFINITY);
}
