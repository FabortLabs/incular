//! Programmatic tree changes must wake an otherwise-idle viewport.

use std::time::{Duration, Instant};

use incular_config::Constraints;
use incular_core::{Color, Size};
use incular_runtime::Runtime;
use incular_widgets::{
    CustomScrollView, Sliver, TreeSliver, TreeSliverNode, Widget, internal::Key,
};

#[test]
fn no_motion_controller_changes_request_one_frame_for_the_owning_runtime() {
    let parent = TreeSliverNode::new("parent").with_children([TreeSliverNode::new("child")]);
    let parent_id = parent.id();
    let sliver = TreeSliver::new(vec![parent], |node, _| {
        Widget::box_(Size::new(30., 40.), Color::WHITE).with_key(*node.content())
    })
    .duration(Duration::ZERO);
    let controller = sliver.controller();
    let mut runtime =
        Runtime::new(CustomScrollView::new([Box::new(sliver) as Box<dyn Sliver>]).into()).unwrap();
    let mut unrelated = Runtime::new(Widget::box_(Size::new(30., 30.), Color::WHITE)).unwrap();
    let host = Constraints::tight(Size::new(800., 600.));
    let time = Instant::now();
    runtime.run_frame_at(host, time).unwrap();
    unrelated.run_frame_at(host, time).unwrap();

    let child = |runtime: &Runtime| runtime.tree().element_with_key(&Key::from("child"));
    assert!(child(&runtime).is_none());
    assert!(!runtime.frame_requested());
    assert!(!unrelated.frame_requested());

    assert!(controller.expand_node_at(parent_id, time + Duration::from_millis(16)));
    assert!(
        runtime.frame_requested(),
        "an idle tree needs a new frame even with no ticker"
    );
    assert!(
        !unrelated.frame_requested(),
        "demand belongs to the viewport being changed"
    );
    assert!(
        child(&runtime).is_none(),
        "nothing paints until the requested frame"
    );
    runtime
        .run_frame_at(host, time + Duration::from_millis(16))
        .unwrap();
    let mounted = child(&runtime).unwrap();
    assert_eq!(
        runtime.tree().element_bounds(mounted).unwrap().origin.y,
        40.
    );
    assert!(!runtime.frame_requested());

    assert!(!controller.expand_node_at(parent_id, time + Duration::from_millis(17)));
    assert!(
        !runtime.frame_requested(),
        "expanding an already-open node is a no-op"
    );
    controller.collapse_all_at(time + Duration::from_millis(32));
    assert!(runtime.frame_requested());
    runtime
        .run_frame_at(host, time + Duration::from_millis(32))
        .unwrap();
    assert!(child(&runtime).is_none());
    assert!(!runtime.frame_requested());

    incular_animation::scheduler::add_post_frame_callback(move |stamp| {
        controller.expand_all_at(stamp);
    });
    let (_, stats) = runtime
        .run_frame_at(host, time + Duration::from_millis(48))
        .unwrap();
    assert!(stats.requested_another_frame);
    assert!(child(&runtime).is_none());
    assert!(!unrelated.frame_requested());
    runtime
        .run_frame_at(host, time + Duration::from_millis(64))
        .unwrap();
    assert!(child(&runtime).is_some());
    assert!(!runtime.frame_requested());
}
