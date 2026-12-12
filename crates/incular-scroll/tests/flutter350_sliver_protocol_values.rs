use std::hash::{DefaultHasher, Hash, Hasher};

use incular_config::{Axis, AxisDirection};
use incular_scroll::{
    SliverConstraints, SliverGeometry, SliverGeometryValidationError, SliverGrowthDirection,
    apply_growth_direction_to_axis_direction,
};

fn constraints() -> SliverConstraints {
    SliverConstraints::new(Axis::Vertical, false, 0., 0., 0., 0., 0., 0., 0., 0.)
}

#[test]
fn all_four_physical_directions_flip_only_when_growth_reverses() {
    use AxisDirection::*;
    use SliverGrowthDirection::*;
    for (given, opposite) in [(Up, Down), (Down, Up), (Right, Left), (Left, Right)] {
        assert_eq!(
            apply_growth_direction_to_axis_direction(given, Forward),
            given
        );
        assert_eq!(
            apply_growth_direction_to_axis_direction(given, Reverse),
            opposite
        );
        let c = constraints().with_axis_direction(given);
        assert_eq!(c.axis_direction(), given);
    }
}

fn constraint_hash(c: &SliverConstraints) -> u64 {
    let mut hasher = DefaultHasher::new();
    c.hash(&mut hasher);
    hasher.finish()
}

#[test]
fn constraints_copies_hash_and_describe_equally() {
    use incular_scroll::SliverUserScrollDirection;
    let original = constraints();
    let copy = original;
    assert_eq!(original, copy);
    assert_eq!(constraint_hash(&original), constraint_hash(&copy));
    assert_eq!(original.to_string(), copy.to_string());
    assert!(!original.to_string().contains('\n'));
    assert_eq!(original.cross_axis_direction, AxisDirection::Right);
    assert_eq!(
        original.user_scroll_direction,
        SliverUserScrollDirection::Idle
    );
    assert_eq!(
        original.normalized_growth_direction(),
        SliverGrowthDirection::Forward
    );
    assert_eq!(
        constraint_hash(&original),
        constraint_hash(&SliverConstraints {
            overlap: -0.,
            ..original
        }),
    );
}

#[test]
fn constraints_retain_independent_directions_when_inferring_normalized_growth() {
    use SliverGrowthDirection::*;
    use incular_scroll::SliverUserScrollDirection;
    let changed = SliverConstraints {
        growth_direction: Reverse,
        user_scroll_direction: SliverUserScrollDirection::Forward,
        scroll_offset: 10.,
        overlap: 20.,
        remaining_paint_extent: 30.,
        cross_axis_extent: 40.,
        viewport_main_axis_extent: 30.,
        ..constraints().with_axis_direction(AxisDirection::Up)
    };
    let direct = SliverConstraints {
        growth_direction: Reverse,
        cross_axis_direction: AxisDirection::Right,
        user_scroll_direction: SliverUserScrollDirection::Forward,
        ..SliverConstraints::new(Axis::Vertical, true, 10., 0., 20., 30., 40., 30., 0., 0.)
    };
    assert_eq!(changed, direct);
    for (c, expected) in [
        (changed, Forward),
        (direct, Forward),
        (direct.with_axis_direction(AxisDirection::Right), Reverse),
        (direct.with_axis_direction(AxisDirection::Left), Forward),
        (
            SliverConstraints {
                growth_direction: Forward,
                ..direct
            },
            Reverse,
        ),
    ] {
        assert_eq!(c.normalized_growth_direction(), expected);
        assert_eq!(c.cross_axis_direction, AxisDirection::Right);
        assert_eq!(c.user_scroll_direction, SliverUserScrollDirection::Forward);
    }

    let other_axis = SliverConstraints {
        cross_axis_direction: AxisDirection::Left,
        ..direct
    };
    let other_user = SliverConstraints {
        user_scroll_direction: SliverUserScrollDirection::Reverse,
        ..direct
    };
    assert_ne!(other_axis, direct);
    assert_ne!(other_user, direct);
    assert!(
        other_axis
            .to_string()
            .contains("crossAxisDirection: AxisDirection.left")
    );
    assert!(other_user.to_string().contains("ScrollDirection.reverse"));
    let invalid = direct
        .with_axis_direction(AxisDirection::Right)
        .validate()
        .unwrap_err();
    assert!(
        invalid
            .to_string()
            .contains("axisDirection\" and the \"crossAxisDirection\" are along the same axis")
    );
}

#[test]
fn sliver_geometry_reports_invalid_paint_bounds_without_altering_them() {
    use SliverGeometryValidationError::*;
    assert_eq!(SliverGeometry::default(), SliverGeometry::ZERO);
    assert_eq!(SliverGeometry::default().validate(), Ok(()));
    assert_eq!(
        SliverGeometry {
            layout_extent: 10.,
            paint_extent: 9.,
            ..SliverGeometry::ZERO
        }
        .validate(),
        Err(LayoutExceedsPaint {
            layout: 10.,
            paint: 9.
        })
    );
    assert_eq!(
        SliverGeometry {
            paint_extent: 9.,
            max_paint_extent: 8.,
            ..SliverGeometry::ZERO
        }
        .validate(),
        Err(MaxPaintTooSmall {
            maximum: 8.,
            paint: 9.
        })
    );
    assert_eq!(
        SliverGeometry {
            paint_extent: 0.5e-10,
            ..SliverGeometry::ZERO
        }
        .validate(),
        Ok(())
    );
    assert_eq!(
        SliverGeometry {
            scroll_offset_correction: Some(-0.),
            ..SliverGeometry::ZERO
        }
        .validate(),
        Err(ZeroCorrection)
    );
}

#[test]
fn sliver_geometry_display_matches_flutter_for_visible_hidden_and_default_values() {
    assert_eq!(
        SliverGeometry::ZERO.to_string(),
        "SliverGeometry(scrollExtent: 0.0, hidden, maxPaintExtent: 0.0)"
    );
    let visible = SliverGeometry {
        scroll_extent: 100.,
        paint_extent: 50.,
        layout_extent: 20.,
        hit_test_extent: 50.,
        cache_extent: 20.,
        visible: true,
        ..SliverGeometry::ZERO
    };
    assert_eq!(
        visible.to_string(),
        concat!(
            "SliverGeometry(scrollExtent: 100.0, paintExtent: 50.0, ",
            "layoutExtent: 20.0, maxPaintExtent: 0.0, cacheExtent: 20.0)",
        )
    );
    let hidden = SliverGeometry {
        scroll_extent: 100.,
        layout_extent: 20.,
        cache_extent: 20.,
        ..SliverGeometry::ZERO
    };
    assert_eq!(
        hidden.to_string(),
        concat!(
            "SliverGeometry(scrollExtent: 100.0, hidden, layoutExtent: 20.0, ",
            "maxPaintExtent: 0.0, cacheExtent: 20.0)",
        )
    );
}

#[test]
fn sliver_diagnostics_keep_invalid_extents_explicit_visibility_and_fractional_details() {
    let invalid = SliverGeometry {
        paint_extent: -2.,
        layout_extent: -2.,
        hit_test_extent: -2.,
        cache_extent: -2.,
        ..SliverGeometry::ZERO
    };
    assert_eq!(
        invalid.to_string(),
        concat!(
            "SliverGeometry(scrollExtent: 0.0, paintExtent: -2.0 (!), maxPaintExtent: 0.0, ",
            "cacheExtent: -2.0)",
        )
    );
    assert_eq!(
        SliverGeometry {
            visible: true,
            ..SliverGeometry::ZERO
        }
        .to_string(),
        "SliverGeometry(scrollExtent: 0.0, paintExtent: 0.0, maxPaintExtent: 0.0)"
    );
    let detailed = SliverGeometry {
        scroll_extent: 13.25,
        paint_extent: 5.,
        paint_origin: -1.,
        layout_extent: 3.,
        max_paint_extent: f32::INFINITY,
        hit_test_extent: 2.,
        has_visual_overflow: true,
        scroll_offset_correction: Some(-4.),
        cache_extent: 4.5,
        ..SliverGeometry::ZERO
    };
    assert_eq!(
        detailed.to_string(),
        concat!(
            "SliverGeometry(scrollExtent: 13.3, paintExtent: 5.0 but not painting, paintOrigin: -1.0, ",
            "layoutExtent: 3.0, maxPaintExtent: Infinity, hitTestExtent: 2.0, hasVisualOverflow: true, ",
            "scrollOffsetCorrection: -4.0, cacheExtent: 4.5)",
        )
    );
}

#[test]
fn sliver_constraints_report_all_nan_properties_in_flutter_order() {
    use incular_scroll::SliverUserScrollDirection;
    let c = SliverConstraints {
        cache_origin: f32::NAN,
        cross_axis_extent: f32::NAN,
        overlap: f32::NAN,
        preceding_scroll_extent: f32::NAN,
        remaining_cache_extent: f32::NAN,
        remaining_paint_extent: f32::NAN,
        scroll_offset: f32::NAN,
        viewport_main_axis_extent: f32::NAN,
        ..constraints()
    };
    assert_eq!(
        c.validate_with_directions(AxisDirection::Left, SliverUserScrollDirection::Idle)
            .unwrap_err()
            .to_string(),
        concat!(
            "SliverConstraints is not valid:\n",
            "  The \"scrollOffset\" is NaN.\n",
            "  The \"overlap\" is NaN.\n",
            "  The \"crossAxisExtent\" is NaN.\n",
            "  The \"scrollOffset\" is NaN, expected greater than or equal to zero.\n",
            "  The \"viewportMainAxisExtent\" is NaN, expected greater than or equal to zero.\n",
            "  The \"remainingPaintExtent\" is NaN, expected greater than or equal to zero.\n",
            "  The \"remainingCacheExtent\" is NaN, expected greater than or equal to zero.\n",
            "  The \"cacheOrigin\" is NaN, expected less than or equal to zero.\n",
            "  The \"precedingScrollExtent\" is NaN, expected greater than or equal to zero.\n",
            "  The constraints are not normalized.\n",
            "The offending constraints were:\n",
            "  SliverConstraints(AxisDirection.down, GrowthDirection.forward, ScrollDirection.idle, ",
            "scrollOffset: NaN, precedingScrollExtent: NaN, remainingPaintExtent: NaN, overlap: NaN, ",
            "crossAxisExtent: NaN, crossAxisDirection: AxisDirection.left, viewportMainAxisExtent: NaN, ",
            "remainingCacheExtent: NaN, cacheOrigin: NaN)",
        ),
    );
}

#[test]
fn sliver_constraints_sign_diagnostics_keep_the_actual_offending_values() {
    use incular_scroll::SliverUserScrollDirection;
    let c = SliverConstraints {
        cache_origin: 1.,
        preceding_scroll_extent: -1.,
        remaining_cache_extent: -1.,
        remaining_paint_extent: -1.,
        scroll_offset: -1.,
        ..constraints()
    };
    assert_eq!(
        c.validate_with_directions(AxisDirection::Left, SliverUserScrollDirection::Idle)
            .unwrap_err()
            .to_string(),
        concat!(
            "SliverConstraints is not valid:\n",
            "  The \"scrollOffset\" is negative.\n",
            "  The \"remainingPaintExtent\" is negative.\n",
            "  The \"remainingCacheExtent\" is negative.\n",
            "  The \"cacheOrigin\" is positive.\n",
            "  The \"precedingScrollExtent\" is negative.\n",
            "  The constraints are not normalized.\n",
            "The offending constraints were:\n",
            "  SliverConstraints(AxisDirection.down, GrowthDirection.forward, ScrollDirection.idle, ",
            "scrollOffset: -1.0, precedingScrollExtent: -1.0, remainingPaintExtent: -1.0, ",
            "crossAxisExtent: 0.0, crossAxisDirection: AxisDirection.left, viewportMainAxisExtent: 0.0, ",
            "remainingCacheExtent: -1.0, cacheOrigin: 1.0)",
        ),
    );
}

#[test]
fn a_valid_sliver_allows_negative_overlap_and_an_explicit_perpendicular_axis() {
    use incular_scroll::SliverUserScrollDirection;
    let c = SliverConstraints {
        overlap: -5.,
        cache_origin: -10.,
        ..constraints()
    };
    assert_eq!(c.validate(), Ok(()));
    assert_eq!(
        c.validate_with_directions(AxisDirection::Left, SliverUserScrollDirection::Forward),
        Ok(()),
    );
    let wrong_axis = c
        .validate_with_directions(AxisDirection::Up, SliverUserScrollDirection::Reverse)
        .unwrap_err()
        .to_string();
    assert!(wrong_axis.contains("are along the same axis."));
    assert!(wrong_axis.contains("ScrollDirection.reverse"));
    assert!(wrong_axis.contains("overlap: -5.0"));
}

#[test]
fn sliver_layout_dimensions_hash_all_four_fields_in_flutter_order() {
    use incular_scroll::SliverLayoutDimensions;

    #[derive(Default)]
    struct Trace(Vec<u8>);
    impl Hasher for Trace {
        fn finish(&self) -> u64 {
            0
        }
        fn write(&mut self, bytes: &[u8]) {
            self.0.extend_from_slice(bytes);
        }
    }
    let inputs = SliverConstraints {
        scroll_offset: 1.,
        preceding_scroll_extent: 2.,
        viewport_main_axis_extent: 3.,
        cross_axis_extent: 4.,
        ..constraints()
    };
    let dimensions = inputs.layout_dimensions();
    assert_eq!(
        dimensions,
        SliverLayoutDimensions {
            scroll_offset: 1.,
            preceding_scroll_extent: 2.,
            viewport_main_axis_extent: 3.,
            cross_axis_extent: 4.,
        }
    );
    let mut actual = Trace::default();
    dimensions.hash(&mut actual);
    let mut expected = Trace::default();
    for value in [1_f32, 2., 3., 4.] {
        value.to_bits().hash(&mut expected);
    }
    assert_eq!(actual.0, expected.0);

    let positive = SliverLayoutDimensions {
        scroll_offset: 0.,
        ..dimensions
    };
    let negative = SliverLayoutDimensions {
        scroll_offset: -0.,
        ..dimensions
    };
    assert_eq!(positive, negative);
    let mut a = Trace::default();
    let mut b = Trace::default();
    positive.hash(&mut a);
    negative.hash(&mut b);
    assert_eq!(a.0, b.0);
}

#[test]
fn full_pixel_ulp_does_not_erase_the_first_or_last_visible_fixed_row() {
    let metrics = incular_scroll::FixedExtentSliverMetrics::new(4_000_000, 9.);
    let position = 16_777_214_f32;
    assert_eq!(
        metrics
            .cache_range_with_exact_edges(position, position + 96., || {
                (f64::from(position), f64::from(position) + 96.)
            })
            .start,
        1_864_134
    );
    let position = 30_000_004_f32;
    let end = position + 93.;
    assert_eq!(end, 30_000_096.);
    assert_eq!(
        metrics.cache_range_with_exact_edges(position, end, || {
            (f64::from(position), f64::from(position) + 93.)
        }),
        3_333_333..3_333_345
    );
}
