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

#[test]
fn constraints_copies_hash_and_describe_equally_and_normalize_growth() {
    fn hash(c: &SliverConstraints) -> u64 {
        let mut s = DefaultHasher::new();
        c.hash(&mut s);
        s.finish()
    }
    use SliverGrowthDirection::*;
    let a = constraints();
    let copy = a;
    assert_eq!(a, copy);
    assert_eq!(hash(&a), hash(&copy));
    assert_eq!(format!("{a:?}"), format!("{copy:?}"));
    assert!(!format!("{a:?}").contains('\n'));
    assert_eq!(a.normalized_growth_direction(), Forward);

    let changed = SliverConstraints {
        growth_direction: Reverse,
        scroll_offset: 10.,
        overlap: 20.,
        remaining_paint_extent: 30.,
        cross_axis_extent: 40.,
        viewport_main_axis_extent: 30.,
        ..a.with_axis_direction(AxisDirection::Up)
    };
    let d = SliverConstraints {
        growth_direction: Reverse,
        ..SliverConstraints::new(Axis::Vertical, true, 10., 0., 20., 30., 40., 30., 0., 0.)
    };
    assert_eq!(changed, d);
    for (c, expected) in [
        (changed, Forward),
        (d, Forward),
        (d.with_axis_direction(AxisDirection::Right), Reverse),
        (d.with_axis_direction(AxisDirection::Left), Forward),
        (
            SliverConstraints {
                growth_direction: Forward,
                ..d
            },
            Reverse,
        ),
    ] {
        assert_eq!(c.normalized_growth_direction(), expected);
    }
    assert_eq!(hash(&a), hash(&SliverConstraints { overlap: -0., ..a }));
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
    assert_eq!(SliverGeometry::ZERO.to_string(),
        "SliverGeometry(scrollExtent: 0.0, hidden, maxPaintExtent: 0.0)");
    let visible = SliverGeometry {
        scroll_extent: 100.,
        paint_extent: 50.,
        layout_extent: 20.,
        hit_test_extent: 50.,
        cache_extent: 20.,
        visible: true,
        ..SliverGeometry::ZERO
    };
    assert_eq!(visible.to_string(), concat!(
        "SliverGeometry(scrollExtent: 100.0, paintExtent: 50.0, ",
        "layoutExtent: 20.0, maxPaintExtent: 0.0, cacheExtent: 20.0)",
    ));
    let hidden = SliverGeometry {
        scroll_extent: 100.,
        layout_extent: 20.,
        cache_extent: 20.,
        ..SliverGeometry::ZERO
    };
    assert_eq!(hidden.to_string(), concat!(
        "SliverGeometry(scrollExtent: 100.0, hidden, layoutExtent: 20.0, ",
        "maxPaintExtent: 0.0, cacheExtent: 20.0)",
    ));
}

#[test]
fn sliver_diagnostics_keep_invalid_extents_explicit_visibility_and_fractional_details() {
    let invalid = SliverGeometry {
        paint_extent: -2., layout_extent: -2., hit_test_extent: -2., cache_extent: -2.,
        ..SliverGeometry::ZERO
    };
    assert_eq!(invalid.to_string(), concat!(
        "SliverGeometry(scrollExtent: 0.0, paintExtent: -2.0 (!), maxPaintExtent: 0.0, ",
        "cacheExtent: -2.0)",
    ));
    assert_eq!(SliverGeometry { visible: true, ..SliverGeometry::ZERO }.to_string(),
        "SliverGeometry(scrollExtent: 0.0, paintExtent: 0.0, maxPaintExtent: 0.0)");
    let detailed = SliverGeometry {
        scroll_extent: 13.25, paint_extent: 5., paint_origin: -1., layout_extent: 3.,
        max_paint_extent: f32::INFINITY, hit_test_extent: 2., has_visual_overflow: true,
        scroll_offset_correction: Some(-4.), cache_extent: 4.5, ..SliverGeometry::ZERO
    };
    assert_eq!(detailed.to_string(), concat!(
        "SliverGeometry(scrollExtent: 13.3, paintExtent: 5.0 but not painting, paintOrigin: -1.0, ",
        "layoutExtent: 3.0, maxPaintExtent: Infinity, hitTestExtent: 2.0, hasVisualOverflow: true, ",
        "scrollOffsetCorrection: -4.0, cacheExtent: 4.5)",
    ));
}
