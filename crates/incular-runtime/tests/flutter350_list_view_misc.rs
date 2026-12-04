//! ListView acceptance, hit order, and resize behavior from Flutter's miscellaneous fixtures.
use incular_animation::AnimationController;
use incular_config::{Constraints, TextDirection};
use incular_core::{
    Color, InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
    PointerSampleMetadata, Size, time::Instant,
};
use incular_rendering::{DisplayList, PaintCommand};
use incular_runtime::Runtime;
use incular_widgets::{
    Column, Directionality, Flexible, GestureDetector, ListView, ScrollController, SizeTransition,
    SizedBox, Text, Widget,
};
use std::{cell::Cell, rc::Rc, time::Duration};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};
const TOP: Color = Color::rgba(50, 60, 70, 255);

fn scene(child: impl Into<Widget>) -> Widget {
    Directionality::new(TextDirection::Ltr, child).into()
}

fn draw(runtime: &mut Runtime, time: Instant) -> DisplayList {
    runtime
        .run_frame_at(Constraints::tight(VIEW), time)
        .unwrap()
        .0
}

fn touch(runtime: &mut Runtime, phase: PointerPhase, position: Offset, time: Instant) {
    let _ = runtime.handle_input_at(
        InputEvent::PointerWithMetadata {
            pointer: 1,
            device: 0,
            kind: PointerDeviceKind::Touch,
            buttons: if phase == PointerPhase::Up {
                0
            } else {
                PRIMARY_POINTER_BUTTON
            },
            button: (phase != PointerPhase::Move).then_some(PRIMARY_POINTER_BUTTON),
            sample: PointerSampleMetadata::default(),
            phase,
            position,
        },
        time,
    );
}

fn drag_result(height: f32) -> (f32, Offset, Offset) {
    let controller = ScrollController::new();
    let hello = Widget::from(Text::new("Hello")).with_key("hello");
    let list =
        ListView::new([SizedBox::new().height(height).child(hello)]).controller(controller.clone());
    let mut runtime = Runtime::new(scene(list)).unwrap();
    let center = |runtime: &Runtime| {
        let tree = runtime.tree();
        let id = tree.element_with_key(&"hello".into()).unwrap();
        let rect = tree.element_bounds(id).unwrap();
        Offset::new(
            rect.origin.x + rect.size.width / 2.,
            rect.origin.y + rect.size.height / 2.,
        )
    };
    let t = Instant::now();
    draw(&mut runtime, t);
    assert_eq!(controller.offset(), 0.);
    let before = center(&runtime);
    touch(&mut runtime, PointerPhase::Down, Offset::new(400., 300.), t);
    touch(&mut runtime, PointerPhase::Move, Offset::new(400., 290.), t);
    draw(&mut runtime, t + Duration::from_millis(1));
    let result = (controller.offset(), before, center(&runtime));
    touch(
        &mut runtime,
        PointerPhase::Up,
        Offset::new(400., 290.),
        t + Duration::from_millis(2),
    );
    result
}

#[test]
fn a_short_block_does_not_accept_the_ten_pixel_drag() {
    let (scroll, before, after) = drag_result(200.);
    assert_eq!(scroll, 0.);
    assert_eq!(before, after);
}

#[test]
fn an_overflowing_block_accepts_the_ten_pixel_drag() {
    let (scroll, before, after) = drag_result(2000.);
    assert_eq!(before, Offset::new(400., 1000.));
    assert!(scroll > 0.);
    assert_eq!(after, Offset::new(400., 1000. - scroll));
}

#[test]
fn reverse_changes_which_row_is_hit_at_the_same_point() {
    let taps = [Rc::new(Cell::new(0)), Rc::new(Cell::new(0))];
    let build = |reverse| {
        let rows = taps.iter().enumerate().map(|(index, tap)| {
            let taps = tap.clone();
            let color = if index == 0 {
                Color::rgba(0, 255, 0, 255)
            } else {
                Color::rgba(0, 0, 255, 255)
            };
            GestureDetector::new(Widget::box_(Size::new(800., 350.), color))
                .on_tap(move || taps.set(taps.get() + 1))
        });
        scene(Widget::from(ListView::new(rows).reverse(reverse)).with_key(u64::from(reverse)))
    };
    let t = Instant::now();
    let target = Offset::new(200., 200.);
    let mut runtime = Runtime::new(build(true)).unwrap();
    draw(&mut runtime, t);
    touch(&mut runtime, PointerPhase::Down, target, t);
    touch(&mut runtime, PointerPhase::Up, target, t);
    assert_eq!([taps[0].get(), taps[1].get()], [0, 1]);

    runtime
        .schedule_update(runtime.tree().root().unwrap(), build(false))
        .unwrap();
    draw(&mut runtime, t);
    touch(&mut runtime, PointerPhase::Down, target, t);
    touch(&mut runtime, PointerPhase::Up, target, t);
    assert_eq!([taps[0].get(), taps[1].get()], [1, 1]);
}

#[test]
fn a_controller_observes_the_mounted_abc_list_at_zero() {
    let controller = ScrollController::new();
    let list = ListView::new(["A", "B", "C"].map(Text::new)).controller(controller.clone());
    let mut runtime = Runtime::new(scene(list)).unwrap();
    draw(&mut runtime, Instant::now());
    assert!(controller.has_clients());
    assert_eq!(controller.offset(), 0.);
}

#[test]
fn expanding_the_viewport_restores_zero_offset_on_the_same_position() {
    let controller = ScrollController::new();
    let animation = AnimationController::new(Duration::from_millis(200));
    let rows = [
        Widget::box_(Size::new(800., 150.), TOP),
        Widget::box_(Size::new(800., 200.), Color::BLACK),
        Widget::box_(Size::new(800., 150.), Color::WHITE),
    ];
    let widget = scene(Column::new([
        Widget::from(Flexible::new(
            ListView::new(rows).controller(controller.clone()),
        )),
        Widget::from(SizeTransition::new(
            animation.clone(),
            SizedBox::new().height(300.).child(Text::new("keyboard")),
        )),
    ]));
    let has_top = |paint: &DisplayList| {
        paint
            .expanded()
            .commands()
            .iter()
            .any(|command| matches!(command, PaintCommand::Rect { color, .. } if *color == TOP))
    };
    let t = Instant::now();
    let mut runtime = Runtime::new(widget).unwrap();
    assert!(has_top(&draw(&mut runtime, t)));
    let lease = controller.attachment_id().unwrap();
    assert_eq!(controller.viewport_extent(), 600.);
    assert_eq!(controller.offset(), 0.);

    animation.forward(t);
    draw(&mut runtime, t + Duration::from_millis(100));
    assert_eq!(controller.viewport_extent(), 450.);
    draw(&mut runtime, t + Duration::from_millis(200));
    assert_eq!(controller.viewport_extent(), 300.);
    controller.jump_to(200.);
    assert!(!has_top(&draw(
        &mut runtime,
        t + Duration::from_millis(201)
    )));
    assert_eq!(controller.offset(), 200.);

    animation.reverse(t + Duration::from_millis(210));
    draw(&mut runtime, t + Duration::from_millis(310));
    assert_eq!(controller.viewport_extent(), 450.);
    assert!(has_top(&draw(&mut runtime, t + Duration::from_millis(410))));
    assert_eq!(controller.viewport_extent(), 600.);
    assert_eq!(controller.offset(), 0.);
    assert_eq!(controller.attachment_id(), Some(lease));
}
