//! Geometry and update scenarios from Flutter 3.50.0's custom_scroll_view_test.dart.

use std::time::{Duration, Instant};

use incular_config::Constraints;
use incular_core::{Offset, Rect, Size};
use incular_runtime::Runtime;
use incular_widgets::{
    CustomScrollView, Directionality, SizedBox, Sliver, SliverLayoutBuilder, SliverToBoxAdapter,
    TextDirection, Viewport, Widget, internal::Key,
};

fn sliver(key: &'static str) -> Box<dyn Sliver> {
    Box::new(
        SliverToBoxAdapter::new(Widget::from(SizedBox::new().height(100.)).with_key(key))
            .with_key(key),
    )
}

fn viewport(keys: &[&'static str], center: &'static str, anchor: f32) -> Widget {
    Directionality::new(
        TextDirection::Ltr,
        CustomScrollView::new(keys.iter().copied().map(sliver))
            .center_key(center)
            .anchor(anchor),
    )
    .into()
}

fn pump(runtime: &mut Runtime, now: Instant) {
    let constraints = Constraints::tight(Size::new(800., 600.));
    for frame in 0..8 {
        let (_, status) = runtime
            .run_frame_at(constraints, now + Duration::from_millis(16 * frame))
            .unwrap();
        if !status.requested_another_frame {
            return;
        }
    }
    panic!("scroll viewport did not settle");
}

fn bounds(runtime: &Runtime, key: &'static str) -> Rect {
    let tree = runtime.tree();
    tree.element_with_key(&Key::from(key))
        .and_then(|id| tree.element_bounds(id))
        .unwrap_or_else(|| panic!("no box bounds for {key}"))
}

fn assert_box(runtime: &Runtime, key: &'static str, y: f32) {
    assert_eq!(
        bounds(runtime, key),
        Rect::from_origin_size(Offset::new(0., y), Size::new(800., 100.))
    );
}

#[test]
fn a_selected_center_keeps_its_origin_when_a_nested_builder_replaces_its_sliver() {
    let scene = |child_key| {
        let builder = SliverLayoutBuilder::sliver(move |_| sliver(child_key)).with_key("outer");
        let slivers: Vec<Box<dyn Sliver>> = vec![sliver("a"), Box::new(builder)];
        Directionality::new(
            TextDirection::Ltr,
            CustomScrollView::new(slivers).center_key("outer"),
        )
        .into()
    };
    let now = Instant::now();
    let mut runtime = Runtime::new(scene("before")).unwrap();
    pump(&mut runtime, now);
    assert_box(&runtime, "before", 0.);
    assert_box(&runtime, "a", -100.);

    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, scene("after")).unwrap();
    pump(&mut runtime, now + Duration::from_secs(1));
    assert_box(&runtime, "after", 0.);
    assert_box(&runtime, "a", -100.);
    assert!(
        runtime
            .tree()
            .element_with_key(&Key::from("before"))
            .is_none()
    );
}

#[test]
fn a_new_center_is_resolved_when_slivers_are_reordered_and_replaced() {
    let now = Instant::now();
    let mut runtime = Runtime::new(viewport(&["a", "b", "c"], "b", 0.)).unwrap();
    pump(&mut runtime, now);
    assert_box(&runtime, "a", -100.);
    assert_box(&runtime, "b", 0.);
    assert_box(&runtime, "c", 100.);

    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root, viewport(&["c", "d", "a"], "d", 0.))
        .unwrap();
    pump(&mut runtime, now + Duration::from_secs(1));
    assert_box(&runtime, "c", -100.);
    assert_box(&runtime, "d", 0.);
    assert_box(&runtime, "a", 100.);
    assert!(runtime.tree().element_with_key(&Key::from("b")).is_none());
}

#[test]
fn an_unchanged_center_key_follows_its_sliver_to_a_new_index() {
    let now = Instant::now();
    let mut runtime = Runtime::new(viewport(&["a", "b", "c"], "b", 0.)).unwrap();
    pump(&mut runtime, now);
    let center_id = runtime.tree().element_with_key(&Key::from("b")).unwrap();
    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root, viewport(&["b", "c", "a"], "b", 0.))
        .unwrap();
    pump(&mut runtime, now + Duration::from_secs(1));
    assert_box(&runtime, "b", 0.);
    assert_box(&runtime, "c", 100.);
    assert_box(&runtime, "a", 200.);
    assert_eq!(
        runtime.tree().element_with_key(&Key::from("b")),
        Some(center_id)
    );
}

#[test]
fn center_can_name_the_first_sliver() {
    let mut runtime = Runtime::new(viewport(&["a", "b"], "a", 0.)).unwrap();
    pump(&mut runtime, Instant::now());
    assert_box(&runtime, "a", 0.);
    assert_box(&runtime, "b", 100.);
}

#[test]
fn center_can_name_the_second_sliver() {
    let mut runtime = Runtime::new(viewport(&["a", "b"], "b", 0.)).unwrap();
    pump(&mut runtime, Instant::now());
    assert_box(&runtime, "a", -100.);
    assert_box(&runtime, "b", 0.);
}

#[test]
fn anchor_one_places_the_center_at_the_trailing_edge() {
    let mut runtime = Runtime::new(viewport(&["a", "b"], "b", 1.)).unwrap();
    pump(&mut runtime, Instant::now());
    assert_box(&runtime, "a", 500.);
    assert_box(&runtime, "b", 600.);
}

#[test]
fn viewport_builder_can_set_a_center_key() {
    let mut runtime = Runtime::new(
        Viewport::builder()
            .slivers([sliver("a"), sliver("b")])
            .center_key("b")
            .build()
            .into(),
    )
    .unwrap();
    pump(&mut runtime, Instant::now());
    assert_box(&runtime, "a", -100.);
    assert_box(&runtime, "b", 0.);
}

#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "must identify exactly one direct sliver")]
fn a_box_child_key_cannot_serve_as_the_sliver_center() {
    let unkeyed: Box<dyn Sliver> = Box::new(SliverToBoxAdapter::new(
        Widget::from(SizedBox::new()).with_key("nested"),
    ));
    let _: Widget = CustomScrollView::new([unkeyed]).center_key("nested").into();
}

#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "must identify exactly one direct sliver")]
fn a_center_key_must_match_only_one_sliver() {
    let _ = viewport(&["a", "a"], "a", 0.);
}

#[test]
fn keyed_center_observes_nested_sliver_state_without_rebuilding_the_viewport() {
    use incular_runtime::Signal;
    use std::{cell::Cell, rc::Rc};

    let changed = Signal::new(false);
    let before_only = Signal::new(0);
    let builds = Rc::new(Cell::new(0));
    let builder = SliverLayoutBuilder::reactive_sliver({
        let changed = changed.clone();
        let before_only = before_only.clone();
        let builds = builds.clone();
        move |_| {
            builds.set(builds.get() + 1);
            if changed.get() {
                sliver("after")
            } else {
                let _ = before_only.get();
                sliver("before")
            }
        }
    })
    .with_key("outer");
    let slivers: Vec<Box<dyn Sliver>> = vec![sliver("a"), Box::new(builder)];
    let scroll = Widget::from(CustomScrollView::new(slivers).center_key("outer"))
        .with_key("observed viewport");
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, scroll).into()).unwrap();
    let now = Instant::now();
    pump(&mut runtime, now);
    assert_box(&runtime, "before", 0.);
    assert_box(&runtime, "a", -100.);
    let viewport = runtime
        .tree()
        .element_with_key(&Key::from("observed viewport"))
        .unwrap();
    let original = runtime.tree().render_id(viewport);
    let calls = builds.get();
    changed.set(true);
    assert!(incular_animation::scheduler::has_scheduled_frame());
    pump(&mut runtime, now + Duration::from_secs(1));
    assert_box(&runtime, "after", 0.);
    assert_box(&runtime, "a", -100.);
    assert!(builds.get() > calls);
    assert_eq!(runtime.tree().render_id(viewport), original);
    assert!(
        runtime
            .tree()
            .element_with_key(&Key::from("before"))
            .is_none()
    );
    let settled = builds.get();
    before_only.set(1);
    assert!(!incular_animation::scheduler::has_scheduled_frame());
    pump(&mut runtime, now + Duration::from_secs(2));
    assert_eq!(builds.get(), settled);
}
