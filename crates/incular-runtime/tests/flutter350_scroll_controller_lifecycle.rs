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
