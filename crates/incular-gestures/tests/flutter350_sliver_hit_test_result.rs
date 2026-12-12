use incular_core::{Offset, Transform};
use incular_gestures::{HitTestResult, SliverHitTestResult};

#[test]
fn wrapping_shares_both_path_and_active_transforms() {
    let translation = Transform::translation(Offset::new(40., 150.));
    let base = HitTestResult::new().into_shared();
    base.push_transform(translation);
    base.add(1);
    let sliver = SliverHitTestResult::wrap(&base);
    assert!(sliver.shared_result().shares_path_with(&base));
    assert_eq!(sliver.path().as_ptr(), base.path().as_ptr());
    assert_eq!(sliver.path()[0].transform, translation);

    sliver.add(2);
    assert_eq!(base.path()[1].target, 2);
    assert_eq!(base.path()[1].transform, translation);
    base.add(3);
    assert_eq!(
        sliver
            .path()
            .iter()
            .map(|entry| entry.target)
            .collect::<Vec<_>>(),
        [1, 2, 3]
    );
    assert_eq!(sliver.path()[2].transform, translation);
}

#[test]
fn logical_offsets_are_independent_and_keep_the_delegate_result() {
    let result = SliverHitTestResult::<()>::new();
    let origin = Some(Offset::ZERO);
    for (main_offset, cross_offset, main, cross, expected, hit) in [
        (0., 0., 0., 0., (0., 0.), true),
        (5., 6., 10., 20., (5., 14.), false),
        (-5., -6., 10., 20., (15., 26.), false),
    ] {
        let mut calls = 0;
        assert_eq!(
            result.add_with_axis_offset(
                origin,
                main_offset,
                cross_offset,
                main,
                cross,
                |branch, child_main, child_cross| {
                    calls += 1;
                    assert!(std::ptr::eq(branch, &result));
                    assert_eq!((child_main, child_cross), expected);
                    hit
                },
            ),
            hit
        );
        assert_eq!(calls, 1);
    }
    assert!(result.path().is_empty());
}

#[test]
fn physical_paint_offset_uses_the_inverse_without_changing_logical_axes() {
    let result = SliverHitTestResult::new();
    assert!(result.add_with_axis_offset(
        Some(Offset::new(7., 11.)),
        5.,
        6.,
        10.,
        20.,
        |branch, main, cross| {
            assert_eq!((main, cross), (5., 14.));
            branch.add(1);
            true
        },
    ));
    result.add(2);
    assert_eq!(
        result.path()[0]
            .transform
            .transform_point(Offset::new(7., 11.)),
        Offset::ZERO
    );
    assert_eq!(result.path()[1].transform, Transform::IDENTITY);
}

#[test]
fn nested_and_missing_paint_offsets_restore_the_parent_stack() {
    let base = HitTestResult::new().into_shared();
    base.push_offset(Offset::new(2., 3.));
    let result = SliverHitTestResult::wrap(&base);
    assert!(!result.add_with_axis_offset(
        Some(Offset::new(7., 11.)),
        0.,
        0.,
        0.,
        0.,
        |branch, _, _| {
            branch.add_with_axis_offset(None, 0., 0., 0., 0., |branch, _, _| {
                branch.add(1);
                true
            });
            branch.add_with_axis_offset(
                Some(Offset::new(-4., 5.)),
                0.,
                0.,
                0.,
                0.,
                |branch, _, _| {
                    branch.add(2);
                    true
                },
            );
            branch.add(3);
            false
        },
    ));
    base.add(4);
    let observed = base
        .path()
        .iter()
        .map(|entry| entry.transform.transform_point(Offset::ZERO))
        .collect::<Vec<_>>();
    assert_eq!(
        observed,
        [
            Offset::new(-5., -8.),
            Offset::new(-1., -13.),
            Offset::new(-5., -8.),
            Offset::new(2., 3.)
        ],
    );
}

#[test]
fn unwinding_a_delegate_does_not_leak_its_transform() {
    let result = SliverHitTestResult::new();
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        result.add_with_axis_offset(Some(Offset::new(7., 11.)), 0., 0., 0., 0., |_, _, _| {
            panic!("delegate failed")
        });
    }));
    assert!(caught.is_err());
    result.add(1);
    assert_eq!(result.path()[0].transform, Transform::IDENTITY);
}
