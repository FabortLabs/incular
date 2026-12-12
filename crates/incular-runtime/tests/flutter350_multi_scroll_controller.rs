//! Shared commands and ambiguous reads across live, separate viewport positions.
use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_animation::Curve;
use incular_config::{Constraints, TextDirection};
use incular_core::{Size, time::Instant};
use incular_runtime::Runtime;
use incular_scroll::{
    MetricOwner, ScrollControllerError as Error, ScrollPhysics, ViewportMetricsUpdate,
};
use incular_widgets::{
    Directionality, ListView, ScrollController, SizedBox, Text, TrackingScrollController, Widget,
    internal::Key,
};

fn view(positions: impl IntoIterator<Item = ScrollController>) -> Widget {
    let children = positions.into_iter().enumerate().map(|(lane, controller)| {
        let rows = (0..8).map(|index| {
            Widget::from(
                SizedBox::new()
                    .height(200.)
                    .child(Text::new(format!("row {index}"))),
            )
            .with_key(Key::Value((1000 * (lane + 1) + index) as u64))
        });
        SizedBox::new()
            .height(500.)
            .child(ListView::new(rows).controller(controller))
    });
    Directionality::new(TextDirection::Ltr, ListView::new(children)).into()
}

fn frame(runtime: &mut Runtime, duration: Instant) {
    runtime
        .run_frame_at(Constraints::tight(Size::new(800., 600.)), duration)
        .unwrap();
}

#[test]
fn group_position_and_offset_reads_require_exactly_one_attached_viewport() {
    let group = TrackingScrollController::new();
    let first = group.create_position();
    let second = group.create_position();
    assert!(matches!(
        group.try_position(),
        Err(Error::NoAttachedPosition)
    ));
    assert_eq!(group.try_offset(), Err(Error::NoAttachedPosition));
    assert_eq!(group.try_jump_to(100.), Err(Error::NoAttachedPosition));
    assert_eq!(
        group.try_animate_to(100., Duration::from_secs(1), Curve::Linear),
        Err(Error::NoAttachedPosition)
    );

    let start = Instant::now();
    let mut runtime = Runtime::new(view([first.clone(), second.clone()])).unwrap();
    frame(&mut runtime, start);
    assert!(first.has_clients() && second.has_clients());
    assert_ne!(first.attachment_id(), second.attachment_id());
    assert!(matches!(
        group.try_position(),
        Err(Error::MultipleAttachedPositions)
    ));
    assert_eq!(group.try_offset(), Err(Error::MultipleAttachedPositions));
    assert_eq!(
        Error::MultipleAttachedPositions.to_string(),
        "ScrollController attached to multiple scroll views."
    );
    assert_eq!((first.offset(), second.offset()), (0., 0.));
    assert_eq!(first.try_offset(), Ok(0.));

    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root, view([first.clone()]))
        .unwrap();
    frame(&mut runtime, start + Duration::from_millis(16));
    assert!(!second.has_clients());
    assert!(group.try_position().unwrap() == first);
    assert_eq!(group.try_offset(), Ok(0.));
}

#[test]
fn group_writes_update_the_pixels_and_mounted_geometry_of_both_views() {
    let group = TrackingScrollController::new();
    let first = group.create_position();
    let second = group.create_position();
    let start = Instant::now();
    let mut runtime = Runtime::new(view([first.clone(), second.clone()])).unwrap();
    frame(&mut runtime, start);
    let row_top = |runtime: &Runtime, key| {
        let element = runtime.tree().element_with_key(&Key::Value(key)).unwrap();
        runtime.tree().element_bounds(element).unwrap().origin.y
    };
    assert_eq!(
        (row_top(&runtime, 1000), row_top(&runtime, 2000)),
        (0., 500.)
    );
    assert_eq!(group.try_jump_to(1.), Ok(true));
    // The original issues an animation to the same offset immediately
    // after jumping. It must not reject the two attached positions.
    assert!(
        group
            .try_animate_to(1., Duration::from_secs(1), Curve::Linear)
            .is_ok()
    );
    frame(&mut runtime, start + Duration::from_millis(16));
    frame(&mut runtime, start + Duration::from_millis(1_017));
    assert_eq!((first.offset(), second.offset()), (1., 1.));
    assert_eq!(
        (row_top(&runtime, 1000), row_top(&runtime, 2000)),
        (-1., 499.)
    );

    assert_eq!(
        group.try_animate_to(101., Duration::from_millis(100), Curve::Linear),
        Ok(true)
    );
    frame(&mut runtime, start + Duration::from_millis(2_000));
    frame(&mut runtime, start + Duration::from_millis(2_050));
    assert_eq!((first.offset(), second.offset()), (51., 51.));
    frame(&mut runtime, start + Duration::from_millis(2_100));
    assert_eq!((first.offset(), second.offset()), (101., 101.));
    assert_eq!(
        (row_top(&runtime, 1000), row_top(&runtime, 2000)),
        (-101., 399.)
    );
    assert_eq!(group.try_offset(), Err(Error::MultipleAttachedPositions));
}

#[test]
fn a_group_command_does_not_write_through_a_reentrant_replacement_lease() {
    let group = TrackingScrollController::new();
    let first = group.create_position();
    let second = group.create_position();
    let extents = ViewportMetricsUpdate::new(1_000., 300., ScrollPhysics::clamping());
    let first_lease = first.try_attach(MetricOwner::of_tree(1)).unwrap();
    let second_lease = second.try_attach(MetricOwner::of_tree(2)).unwrap();
    first_lease.announce_attached();
    second_lease.announce_attached();
    first_lease.update_extents(extents).unwrap();
    second_lease.update_extents(extents).unwrap();
    let old_id = second_lease.id();
    let lease = Rc::new(RefCell::new(Some(second_lease)));
    let user = first.add_position_listener({
        let lease = lease.clone();
        let second = second.clone();
        move || {
            let Some(old) = lease.borrow_mut().take() else {
                return;
            };
            old.detach();
            let next = second.try_attach(MetricOwner::of_tree(3)).unwrap();
            next.announce_attached();
            next.update_extents(extents).unwrap();
            assert!(second.jump_to(12.));
            *lease.borrow_mut() = Some(next);
        }
    });

    assert_eq!(group.try_jump_to(100.), Ok(true));
    assert_eq!(first.offset(), 100.);
    assert_eq!(second.offset(), 12.);
    assert_ne!(second.attachment_id(), Some(old_id));
    drop(user);
    assert_eq!(group.try_jump_to(200.), Ok(true));
    assert_eq!((first.offset(), second.offset()), (200., 200.));
}
