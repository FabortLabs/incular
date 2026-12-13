use std::{borrow::Cow, ptr};

use incular_config::{
    Alignment, AlignmentDirectional, AlignmentGeometry, EdgeInsets, EdgeInsetsDirectional,
    EdgeInsetsGeometry, FractionalOffset, TextDirection,
};

macro_rules! check_endpoints {
    ($ty:ty, $first:expr, $end:expr) => {{
        let first: $ty = $first;
        let second = std::hint::black_box(first);
        let end: $ty = $end;
        assert!(!ptr::eq(&first, &second));
        assert!(<$ty>::lerp_ref(None, None, 0.).is_none());

        for t in [0., 0.5, 1., 1.25, f32::NAN] {
            let Some(Cow::Borrowed(result)) = <$ty>::lerp_ref(Some(&first), Some(&first), t) else {
                panic!("identical endpoints must retain the same reference");
            };
            assert!(ptr::eq(result, &first));
        }

        let Some(Cow::Owned(result)) = <$ty>::lerp_ref(Some(&first), Some(&second), 0.5) else {
            panic!("separate endpoints must interpolate even when numerically equal");
        };
        assert_eq!(result, first);
        for (a, b) in [
            (None, Some(&end)),
            (Some(&first), None),
            (Some(&first), Some(&end)),
        ] {
            let actual = <$ty>::lerp_ref(a, b, 0.25);
            assert!(matches!(&actual, Some(Cow::Owned(_))));
            assert_eq!(
                actual.map(Cow::into_owned),
                <$ty>::lerp_optional(a.copied(), b.copied(), 0.25)
            );
        }
    }};
}

#[test]
fn physical_alignment_identity() {
    check_endpoints!(Alignment, Alignment::TOP_LEFT, Alignment::CENTER);
}

#[test]
fn general_alignment_identity_and_mixed_resolution() {
    check_endpoints!(
        AlignmentGeometry,
        AlignmentGeometry::TOP_LEFT,
        AlignmentGeometry::BOTTOM_END
    );
    let mixed = AlignmentGeometry::lerp_ref(
        Some(&AlignmentGeometry::TOP_LEFT),
        Some(&AlignmentGeometry::BOTTOM_END),
        0.25,
    )
    .unwrap();
    assert_eq!(
        mixed.resolve(TextDirection::Ltr),
        Alignment::new(-0.5, -0.5)
    );
    assert_eq!(mixed.resolve(TextDirection::Rtl), Alignment::new(-1., -0.5));
}

#[test]
fn directional_alignment_identity() {
    check_endpoints!(
        AlignmentDirectional,
        AlignmentDirectional::TOP_START,
        AlignmentDirectional::BOTTOM_END
    );
}

#[test]
fn fractional_offset_identity() {
    check_endpoints!(
        FractionalOffset,
        FractionalOffset::new(1., 2.),
        FractionalOffset::TOP_LEFT
    );
}

#[test]
fn physical_insets_identity() {
    check_endpoints!(
        EdgeInsets,
        EdgeInsets::from_ltrb(1., 2., 3., 4.),
        EdgeInsets::ZERO
    );
}

#[test]
fn general_insets_identity_and_mixed_resolution() {
    let physical = EdgeInsetsGeometry::from(EdgeInsets::from_ltrb(4., 8., 12., 16.));
    let directional =
        EdgeInsetsGeometry::from(EdgeInsetsDirectional::from_steb(40., 32., 20., 16.));
    check_endpoints!(EdgeInsetsGeometry, physical, directional);
    let mixed = EdgeInsetsGeometry::lerp_ref(Some(&physical), Some(&directional), 0.25).unwrap();
    assert_eq!(
        mixed.resolve(TextDirection::Ltr),
        EdgeInsets::from_ltrb(13., 14., 14., 16.)
    );
    assert_eq!(
        mixed.resolve(TextDirection::Rtl),
        EdgeInsets::from_ltrb(8., 14., 19., 16.)
    );
}

#[test]
fn directional_insets_identity() {
    check_endpoints!(
        EdgeInsetsDirectional,
        EdgeInsetsDirectional::from_steb(4., 3., 2., 1.),
        EdgeInsetsDirectional::ZERO
    );
}
