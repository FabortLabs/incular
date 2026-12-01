use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_animation::Curve;
use incular_config::Constraints;
use incular_core::{Size, time::Instant};
use incular_runtime::Runtime;
use incular_scroll::{ScrollController, ScrollNotificationType};
use incular_widgets::{ConstrainedBox, ListView, SizedBox};

#[test]
fn removing_the_list_on_the_frame_its_driven_scroll_ends_retires_the_motion() {
    let controller = ScrollController::new();
    let viewport = Constraints::tight(Size::new(800., 600.));
    let mut runtime = Runtime::new(
        ConstrainedBox::new(
            viewport,
            ListView::new([SizedBox::new().height(200_000.)]).controller(controller.clone()),
        )
        .into(),
    )
    .unwrap();
    let start = Instant::now();
    runtime.run_frame_at(viewport, start).unwrap();
    assert!(controller.attachment_id().is_some());

    let events = Rc::new(RefCell::new(Vec::new()));
    let _subscription = controller.add_listener({
        let events = events.clone();
        let live = controller.clone();
        move |notification| {
            events.borrow_mut().push((
                notification.kind,
                notification.metrics.pixels,
                live.attachment_id().is_some(),
            ));
            false
        }
    });
    let completion =
        controller.animate_to_completion(1_000., Duration::from_secs(1), Curve::Linear);
    runtime.run_frame_at(viewport, start).unwrap();
    assert!(!completion.is_complete());
    assert!(
        events
            .borrow()
            .iter()
            .any(|(kind, _, _)| *kind == ScrollNotificationType::Start)
    );
    events.borrow_mut().clear();

    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root, ConstrainedBox::empty(viewport).into())
        .unwrap();
    runtime
        .run_frame_at(viewport, start + Duration::from_secs(2))
        .unwrap();
    assert!(controller.attachment_id().is_none());
    assert!(
        completion.is_complete(),
        "teardown must complete the retired request"
    );
    assert_eq!(
        events
            .borrow()
            .iter()
            .filter_map(|(kind, pixels, attached)| {
                (*kind == ScrollNotificationType::Update).then_some((*pixels, *attached))
            })
            .collect::<Vec<_>>(),
        [(1_000., true)],
        "the final transient tick may run before, never after, disposing the view",
    );
    events.borrow_mut().clear();
    runtime
        .run_frame_at(viewport, start + Duration::from_secs(3))
        .unwrap();
    assert!(
        events.borrow().is_empty(),
        "the stale driver must not publish later"
    );
}

#[test]
fn checked_scroll_controller_reads_require_an_attached_position() {
    use incular_scroll::ScrollControllerError;

    let controller = ScrollController::new();
    assert!(!controller.has_clients());
    assert_eq!(
        controller.try_position().unwrap_err(),
        ScrollControllerError::NoAttachedPosition
    );
    assert_eq!(
        controller.try_offset(),
        Err(ScrollControllerError::NoAttachedPosition)
    );
    assert_eq!(
        controller.offset(),
        0.,
        "the low-level state is still readable"
    );
}

#[test]
fn checked_scroll_controller_writes_reject_before_attachment_and_after_detach() {
    use incular_scroll::ScrollControllerError;

    let controller = ScrollController::new();
    let frame = Constraints::tight(Size::new(200., 200.));
    let start = Instant::now();
    let mut runtime = Runtime::new(
        ConstrainedBox::new(
            frame,
            ListView::new([SizedBox::new().height(2_000.)]).controller(controller.clone()),
        )
        .into(),
    )
    .unwrap();
    let rejected = || {
        assert_eq!(
            controller.try_jump_to(100.),
            Err(ScrollControllerError::NoAttachedPosition)
        );
        assert!(matches!(
            controller.try_animate_to(300., Duration::from_secs(1), Curve::Linear),
            Err(ScrollControllerError::NoAttachedPosition)
        ));
    };
    rejected();
    runtime.run_frame_at(frame, start).unwrap();
    assert_eq!(controller.try_offset(), Ok(0.));
    assert_eq!(controller.try_position().unwrap(), &controller);
    assert_eq!(controller.try_jump_to(100.), Ok(true));
    let completion = controller
        .try_animate_to(300., Duration::from_secs(1), Curve::Linear)
        .unwrap();
    runtime.run_frame_at(frame, start).unwrap();
    assert!(!completion.is_complete());
    runtime
        .run_frame_at(frame, start + Duration::from_secs(1))
        .unwrap();
    assert!(completion.is_complete());
    assert_eq!(controller.try_offset(), Ok(300.));
    runtime
        .schedule_update(
            runtime.tree().root().unwrap(),
            ConstrainedBox::empty(frame).into(),
        )
        .unwrap();
    runtime
        .run_frame_at(frame, start + Duration::from_secs(2))
        .unwrap();
    assert!(!controller.has_clients());
    rejected();
    assert_eq!(
        controller.try_offset(),
        Err(ScrollControllerError::NoAttachedPosition)
    );
}

#[test]
fn list_controller_replacement_keeps_the_live_position_but_keyed_remount_resets_it() {
    use incular_core::{Color, Offset};
    use incular_scroll::{ScrollControllerError, ScrollPhysics};
    use incular_widgets::{Widget, internal::Key};

    let first = ScrollController::new();
    let next = ScrollController::new();
    let frame = Constraints::tight(Size::new(800., 600.));
    let scene = |c: &ScrollController, generation: u64, physics: Option<ScrollPhysics>| {
        let rows = (0..50).map(|i| {
            Widget::box_(Size::new(800., 200.), Color::BLACK).with_key(Key::Value(100 + i))
        });
        let mut list = ListView::new(rows).controller(c.clone());
        if let Some(physics) = physics {
            list = list.physics(physics);
        }
        ConstrainedBox::new(frame, Widget::from(list).with_key(Key::Value(generation))).into()
    };
    let clock = Instant::now();
    let mut runtime = Runtime::new(scene(&first, 1, None)).unwrap();
    let assert_scroll = |runtime: &Runtime, c: &ScrollController, offset: f32, row: u64| {
        assert_eq!(c.try_offset(), Ok(offset));
        let tree = runtime.tree();
        let tile = tree.element_with_key(&Key::Value(100 + row)).unwrap();
        assert_eq!(
            tree.element_bounds(tile).unwrap().origin,
            Offset::new(0., 200. * row as f32 - offset)
        );
    };
    runtime.run_frame_at(frame, clock).unwrap();
    assert_scroll(&runtime, &first, 0., 0);
    let original = first.attachment_id().unwrap();
    assert_eq!(first.try_jump_to(653.), Ok(true));
    assert_eq!(first.try_offset(), Ok(653.));
    runtime.run_frame_at(frame, clock).unwrap();
    assert_scroll(&runtime, &first, 653., 3);
    let finished = first
        .try_animate_to(326., Duration::from_millis(300), Curve::Ease)
        .unwrap();
    runtime.run_frame_at(frame, clock).unwrap();
    let animate_end = clock + Duration::from_millis(300);
    runtime.run_frame_at(frame, animate_end).unwrap();
    assert!(finished.is_complete());
    assert_scroll(&runtime, &first, 326., 3);

    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root, scene(&first, 2, None))
        .unwrap();
    runtime.run_frame_at(frame, animate_end).unwrap();
    assert_ne!(first.attachment_id(), Some(original));
    assert_scroll(&runtime, &first, 0., 0);
    assert_eq!(first.try_jump_to(653.), Ok(true));
    runtime
        .schedule_update(root, scene(&next, 2, None))
        .unwrap();
    runtime.run_frame_at(frame, animate_end).unwrap();
    assert_scroll(&runtime, &next, 653., 3);
    assert_eq!(
        first.try_offset(),
        Err(ScrollControllerError::NoAttachedPosition)
    );
    assert_eq!(
        first.try_jump_to(120.),
        Err(ScrollControllerError::NoAttachedPosition)
    );
    assert!(matches!(
        first.try_animate_to(132., Duration::from_millis(300), Curve::Ease),
        Err(ScrollControllerError::NoAttachedPosition)
    ));
    let bounced = ScrollPhysics::BOUNCING;
    runtime
        .schedule_update(root, scene(&next, 2, Some(bounced)))
        .unwrap();
    runtime.run_frame_at(frame, animate_end).unwrap();
    assert_scroll(&runtime, &next, 653., 3);
    assert_eq!(next.try_jump_to(432.), Ok(true));
    assert_eq!(next.try_offset(), Ok(432.));
    runtime.run_frame_at(frame, animate_end).unwrap();
    assert_scroll(&runtime, &next, 432., 3);
}

#[test]
fn list_remount_reapplies_a_nonzero_configured_start_instead_of_the_retired_offset() {
    use incular_widgets::{Widget, internal::Key};

    let controller = ScrollController::new().with_initial_scroll_offset(91.);
    let frame = Constraints::tight(Size::new(200., 200.));
    let scene = |key| {
        let list = ListView::new([SizedBox::new().height(2_000.)]).controller(controller.clone());
        ConstrainedBox::new(frame, Widget::from(list).with_key(Key::Value(key))).into()
    };
    let mut runtime = Runtime::new(scene(1)).unwrap();
    let now = Instant::now();
    runtime.run_frame_at(frame, now).unwrap();
    assert_eq!(controller.try_offset(), Ok(91.));
    assert_eq!(controller.try_jump_to(420.), Ok(true));
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, scene(2)).unwrap();
    runtime.run_frame_at(frame, now).unwrap();
    assert_eq!(controller.try_offset(), Ok(91.));
}

#[test]
fn replacing_only_the_list_controller_keeps_the_original_drive_and_completion_alive() {
    use incular_widgets::NotificationListener;

    let updates = Rc::new(RefCell::new(Vec::new()));
    let ends = Rc::new(RefCell::new(Vec::new()));
    let starts = Rc::new(RefCell::new(Vec::new()));
    let handoff = Rc::new(RefCell::new(Vec::new()));
    let first = ScrollController::new().with_on_detach({
        let handoff = handoff.clone();
        move |position| {
            handoff
                .borrow_mut()
                .push(("detach", position.offset(), position.is_scrolling()))
        }
    });
    let next = ScrollController::new().with_on_attach({
        let handoff = handoff.clone();
        move |position| {
            handoff
                .borrow_mut()
                .push(("attach", position.offset(), position.is_scrolling()))
        }
    });
    let viewport = Constraints::tight(Size::new(800., 600.));
    let scene = |controller: &ScrollController| {
        NotificationListener::new(
            ListView::new([SizedBox::new().height(3_000.)]).controller(controller.clone()),
        )
        .on_notification({
            let starts = starts.clone();
            let updates = updates.clone();
            let ends = ends.clone();
            move |note| {
                match note.kind {
                    ScrollNotificationType::Start => starts.borrow_mut().push(note.metrics.pixels),
                    ScrollNotificationType::Update => {
                        updates.borrow_mut().push(note.metrics.pixels)
                    }
                    ScrollNotificationType::End => ends.borrow_mut().push(note.metrics.pixels),
                    _ => {}
                }
                false
            }
        })
        .into()
    };
    let mut runtime = Runtime::new(scene(&first)).unwrap();
    let now = Instant::now();
    runtime.run_frame_at(viewport, now).unwrap();
    let completion = first
        .try_animate_to(400., Duration::from_secs(1), Curve::Linear)
        .unwrap();
    runtime.run_frame_at(viewport, now).unwrap();
    let at_250 = now + Duration::from_millis(250);
    runtime.run_frame_at(viewport, at_250).unwrap();
    assert_eq!(first.try_offset(), Ok(100.));
    assert!(!completion.is_complete());
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, scene(&next)).unwrap();
    runtime.run_frame_at(viewport, at_250).unwrap();
    assert!(!first.has_clients());
    assert_eq!(next.try_offset(), Ok(100.));
    assert_eq!(
        *handoff.borrow(),
        [("detach", 100., true), ("attach", 100., true)]
    );
    assert!(!completion.is_complete());
    assert!(ends.borrow().is_empty());
    runtime
        .run_frame_at(viewport, now + Duration::from_millis(500))
        .unwrap();
    assert_eq!(next.try_offset(), Ok(200.));
    assert!(!completion.is_complete());
    runtime
        .run_frame_at(viewport, now + Duration::from_secs(1))
        .unwrap();
    assert_eq!(next.try_offset(), Ok(400.));
    assert!(completion.is_complete());
    assert_eq!(*starts.borrow(), [0.]);
    assert_eq!(*updates.borrow(), [100., 200., 400.]);
    assert_eq!(*ends.borrow(), [400.]);
}
