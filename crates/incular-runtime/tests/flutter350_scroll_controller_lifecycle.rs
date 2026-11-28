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
