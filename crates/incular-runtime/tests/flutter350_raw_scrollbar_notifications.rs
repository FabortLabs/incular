//! RawScrollbar descendant metrics and mixed-axis routing in Flutter 3.50.0.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use incular_config::{Axis, Constraints, TextDirection};
use incular_core::{
    Color, InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
    PointerSampleMetadata, Rect, Size,
};
use incular_rendering::{DisplayList, PaintCommand};
use incular_runtime::Runtime;
use incular_scroll::{ScrollController, ScrollNotificationType};
use incular_widgets::{
    Directionality, RawScrollbar, ScrollBehavior, ScrollConfiguration, SingleChildScrollView,
    Widget,
};

const SIZE: Size = Size {
    width: 800.,
    height: 600.,
};
const INK: Color = Color::rgba(188, 188, 188, 102);

fn nested(vertical: &ScrollController, horizontal: &ScrollController) -> SingleChildScrollView {
    SingleChildScrollView::new(
        SingleChildScrollView::new(Widget::box_(Size::new(1000., 1000.), Color::WHITE))
            .scroll_direction(Axis::Horizontal)
            .controller(horizontal.clone()),
    )
    .controller(vertical.clone())
}

fn mount(widget: impl Into<Widget>) -> Runtime {
    Runtime::new(
        Directionality::new(
            TextDirection::Ltr,
            ScrollConfiguration::new(widget).behavior(ScrollBehavior::new().scrollbars(false)),
        )
        .into(),
    )
    .unwrap()
}

fn frame(runtime: &mut Runtime, at: Instant) -> DisplayList {
    runtime
        .run_frame_at(Constraints::tight(SIZE), at)
        .unwrap()
        .0
}

fn thumbs(list: &DisplayList) -> Vec<Rect> {
    list.expanded()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::Rect { rect, color } if *color == INK => Some(*rect),
            _ => None,
        })
        .collect()
}

fn vertical_rect(y: f32) -> Rect {
    Rect::from_origin_size(Offset::new(794., y), Size::new(6., 360.))
}

fn horizontal_rect(x: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, 594.), Size::new(640., 6.))
}

#[test]
fn the_predicate_sees_initial_inner_and_outer_metrics_in_bubbling_order() {
    let outer = ScrollController::new();
    let inner = ScrollController::new();
    let received = Rc::new(RefCell::new(Vec::new()));
    let child = SingleChildScrollView::new(
        SingleChildScrollView::new(Widget::box_(Size::ZERO, Color::WHITE)).controller(inner),
    )
    .controller(outer.clone());
    let widget = RawScrollbar::new(outer)
        .thumb_visibility(true)
        .notification_predicate({
            let received = received.clone();
            move |notification| {
                received
                    .borrow_mut()
                    .push((notification.kind, notification.depth));
                notification.depth == 0
            }
        })
        .with_child(child);
    let mut runtime = mount(widget);
    let at = Instant::now();
    frame(&mut runtime, at);
    frame(&mut runtime, at + Duration::from_millis(300));
    assert_eq!(
        *received.borrow(),
        [
            (ScrollNotificationType::Update, 1),
            (ScrollNotificationType::Update, 0)
        ]
    );
}

#[test]
fn an_attached_vertical_controller_ignores_accepted_horizontal_metrics() {
    let vertical = ScrollController::new();
    let horizontal = ScrollController::new();
    let accepted_horizontal = Rc::new(Cell::new(0));
    let bar = RawScrollbar::new(vertical.clone())
        .thumb_visibility(true)
        .notification_predicate({
            let accepted_horizontal = accepted_horizontal.clone();
            move |notification| {
                if notification.metrics.axis == Axis::Horizontal {
                    accepted_horizontal.set(accepted_horizontal.get() + 1);
                }
                notification.depth <= 1
            }
        })
        .with_child(nested(&vertical, &horizontal));
    let mut runtime = mount(bar);
    let at = Instant::now();
    frame(&mut runtime, at);
    assert_eq!(
        thumbs(&frame(&mut runtime, at + Duration::from_millis(300))),
        [vertical_rect(0.)]
    );
    accepted_horizontal.set(0);
    assert!(horizontal.jump_to(10.));
    assert!(accepted_horizontal.get() > 0);
    assert_eq!(vertical.offset(), 0.);
    assert_eq!(
        thumbs(&frame(&mut runtime, at + Duration::from_millis(316))),
        [vertical_rect(0.)]
    );
}

#[test]
fn filtering_out_bar_updates_keeps_the_prior_paint_geometry() {
    let vertical = ScrollController::new();
    let horizontal = ScrollController::new();
    let permit = Rc::new(Cell::new(true));
    let bar = RawScrollbar::new(vertical.clone())
        .thumb_visibility(true)
        .notification_predicate({
            let permit = permit.clone();
            move |notification| permit.get() && notification.depth == 0
        })
        .with_child(nested(&vertical, &horizontal));
    let mut runtime = mount(bar);
    let at = Instant::now();
    frame(&mut runtime, at);
    assert_eq!(
        thumbs(&frame(&mut runtime, at + Duration::from_millis(300))),
        [vertical_rect(0.)]
    );
    permit.set(false);
    assert!(vertical.jump_to(50.));
    assert_eq!(
        thumbs(&frame(&mut runtime, at + Duration::from_millis(316))),
        [vertical_rect(0.)]
    );
    permit.set(true);
    assert!(vertical.jump_to(100.));
    assert_eq!(
        thumbs(&frame(&mut runtime, at + Duration::from_millis(332))),
        [vertical_rect(60.)]
    );
}

fn drag(runtime: &mut Runtime, at: Instant, from: Offset, to: Offset) {
    for (ms, phase, position) in [
        (0, PointerPhase::Down, from),
        (300, PointerPhase::Move, to),
        (320, PointerPhase::Up, to),
    ] {
        let _ = runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer: 1,
                device: 2,
                phase,
                kind: PointerDeviceKind::Touch,
                position,
                buttons: u32::from(matches!(phase, PointerPhase::Down | PointerPhase::Move)),
                button: matches!(phase, PointerPhase::Down | PointerPhase::Up)
                    .then_some(PRIMARY_POINTER_BUTTON),
                sample: PointerSampleMetadata::default(),
            },
            at + Duration::from_millis(ms),
        );
        frame(runtime, at + Duration::from_millis(ms));
    }
}

#[test]
fn nested_scrollbars_route_each_drag_only_to_the_matching_axis() {
    let vertical = ScrollController::new();
    let horizontal = ScrollController::new();
    let bar = RawScrollbar::new(vertical.clone())
        .thumb_visibility(true)
        .with_child(
            RawScrollbar::new(horizontal.clone())
                .thumb_visibility(true)
                .notification_predicate(|notification| notification.depth == 1)
                .with_child(nested(&vertical, &horizontal)),
        );
    let mut runtime = mount(bar);
    let at = Instant::now();
    frame(&mut runtime, at);
    let initial = thumbs(&frame(&mut runtime, at + Duration::from_millis(300)));
    assert_eq!(initial.len(), 2);
    assert!(initial.contains(&vertical_rect(0.)) && initial.contains(&horizontal_rect(0.)));

    drag(
        &mut runtime,
        at + Duration::from_millis(310),
        Offset::new(797., 45.),
        Offset::new(797., 55.),
    );
    assert!(vertical.offset() > 0.);
    assert_eq!(horizontal.offset(), 0.);
    let y = vertical.offset();

    drag(
        &mut runtime,
        at + Duration::from_millis(700),
        Offset::new(45., 597.),
        Offset::new(55., 597.),
    );
    assert_eq!(vertical.offset(), y);
    assert!(horizontal.offset() > 0.);
    let after = thumbs(&frame(&mut runtime, at + Duration::from_millis(1100)));
    assert!(after.contains(&vertical_rect(10.)) && after.contains(&horizontal_rect(10.)));
}
