//! Edge dragging through the real mounted scroll position and frame scheduler.
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use incular_config::{Constraints, TextDirection};
use incular_core::{Offset, Rect, Size, time::Instant};
use incular_runtime::Runtime;
use incular_scroll::{ScrollController, ScrollPhysics};
use incular_widgets::{
    Builder, Center, Directionality, EdgeDragScrollError, EdgeDragViewport,
    EdgeDraggingAutoScroller, ListView, Scrollable, ScrollableState, SizedBox, Text, Transform,
    Widget, internal::Key,
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};
const SCROLL: Key = Key::Value(777);

fn frame(runtime: &mut Runtime, now: Instant) {
    runtime.run_frame_at(Constraints::tight(VIEW), now).unwrap();
}

fn scaled_viewport(
    physics: ScrollPhysics,
) -> (Runtime, ScrollController, ScrollableState, Instant) {
    let controller = ScrollController::new();
    let state = Rc::new(RefCell::new(None));
    let list = ListView::builder(20, {
        let state = state.clone();
        move |index| {
            SizedBox::new()
                .height(100.)
                .child(Center::new(Builder::new({
                    let state = state.clone();
                    move |context| {
                        if index == 0 {
                            state.replace(Some(Scrollable::of(context)));
                        }
                        Text::new(format!("Item {index}")).into()
                    }
                })))
        }
    })
    .controller(controller.clone())
    .physics(physics);
    let scene = Directionality::new(
        TextDirection::Ltr,
        Center::new(Transform::scale(
            0.5,
            SizedBox::square(400.).child(Widget::from(list).with_key(SCROLL)),
        )),
    );
    let now = Instant::now();
    let mut runtime = Runtime::new(scene.into()).unwrap();
    frame(&mut runtime, now);
    let scoped = state.take().expect("first visible row has a live viewport");
    assert_eq!(scoped.controller(), &controller);
    (runtime, controller, scoped, now)
}

fn geometry(runtime: &Runtime) -> EdgeDragViewport {
    let tree = runtime.tree();
    let id = tree.element_with_key(&SCROLL).unwrap();
    let (transform, size) = tree.element_geometry(id).unwrap();
    assert_eq!(size, Size::new(400., 400.));
    EdgeDragViewport::new(size, transform)
}

/// scrollable_helpers_test.dart:653. The full 400px local target and its
/// actual 0.5-scale painted viewport both map to 200px in the window.
#[test]
fn a_full_size_proxy_is_valid_inside_a_scaled_viewport() {
    let (mut runtime, controller, scrollable, now) = scaled_viewport(ScrollPhysics::CLAMPING);
    let dimensions = geometry(&runtime);
    let rect = Rect::from_origin_size(Offset::ZERO, dimensions.size);
    assert_eq!(
        dimensions.local_to_window.transform_rect_bbox(rect).size,
        Size::new(200., 200.)
    );

    let scroller = EdgeDraggingAutoScroller::new(scrollable, 1.);
    assert_eq!(
        scroller.start_auto_scroll_if_necessary(dimensions, rect),
        Ok(false)
    );
    frame(&mut runtime, now + Duration::from_millis(16));
    assert!(!scroller.scrolling());
    assert_eq!(controller.offset(), 0.);
    scroller.stop_auto_scroll();
    frame(&mut runtime, now + Duration::from_secs(2));
    assert_eq!(controller.offset(), 0.);
}

#[test]
fn a_proxy_beyond_the_scaled_edge_drives_and_stops_one_live_activity() {
    let (mut runtime, controller, scrollable, now) = scaled_viewport(ScrollPhysics::CLAMPING);
    let dimensions = geometry(&runtime);
    let callbacks = Rc::new(Cell::new(0));
    let activity = Rc::new(RefCell::new(Vec::new()));
    let _observe = controller.add_scrolling_listener({
        let activity = activity.clone();
        let controller = controller.clone();
        move || activity.borrow_mut().push(controller.is_scrolling())
    });
    let scroller = EdgeDraggingAutoScroller::new(scrollable, 1.).on_scroll_view_scrolled({
        let callbacks = callbacks.clone();
        move || callbacks.set(callbacks.get() + 1)
    });
    let proxy = Rect::from_origin_size(Offset::new(0., 390.), Size::new(100., 40.));
    assert_eq!(
        scroller.start_auto_scroll_if_necessary(dimensions, proxy),
        Ok(true)
    );
    frame(&mut runtime, now + Duration::from_millis(16));
    frame(&mut runtime, now + Duration::from_millis(516));
    assert_eq!(controller.offset(), 7.5);
    assert_eq!(callbacks.get(), 0);
    frame(&mut runtime, now + Duration::from_millis(1016));
    assert_eq!(controller.offset(), 15.);
    assert_eq!(callbacks.get(), 1);
    scroller.stop_auto_scroll();
    frame(&mut runtime, now + Duration::from_secs(3));
    assert_eq!(controller.offset(), 15.);
    assert!(!scroller.scrolling());
    assert!(!controller.is_scrolling());
    assert_eq!(*activity.borrow(), [true, false]);
}

#[test]
fn invalid_size_and_disallowed_physics_do_not_move_the_viewport() {
    let (runtime, controller, scrollable, _) = scaled_viewport(ScrollPhysics::NEVER_SCROLLABLE);
    let dimensions = geometry(&runtime);
    let scroller = EdgeDraggingAutoScroller::new(scrollable, 1.);
    assert_eq!(
        scroller.start_auto_scroll_if_necessary(
            dimensions,
            Rect::from_origin_size(Offset::ZERO, Size::new(401., 400.)),
        ),
        Err(EdgeDragScrollError::TargetTooLarge)
    );
    assert_eq!(
        scroller.start_auto_scroll_if_necessary(
            dimensions,
            Rect::from_origin_size(Offset::new(0., 390.), Size::new(100., 40.)),
        ),
        Ok(false)
    );
    assert_eq!(controller.offset(), 0.);
    assert!(!scroller.scrolling());
}
