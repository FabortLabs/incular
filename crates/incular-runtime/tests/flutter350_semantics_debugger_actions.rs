//! Pointer gestures drive the debugger's semantics graph, not raw children.
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use incular_config::{Constraints, TextDirection};
use incular_core::{
    Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, Size, time::Instant,
};
use incular_runtime::Runtime;
use incular_widgets::{
    Column, Directionality, ExcludeSemantics, GestureDetector, HitTestBehavior, RawPointerEvent,
    Semantics, SemanticsDebugger, SizedBox, Widget,
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

type Calls = Rc<RefCell<Vec<&'static str>>>;

fn button(on_action: &'static str, trace: &Calls) -> Widget {
    let raw = trace.clone();
    let spec = trace.clone();
    let button = GestureDetector::new(SizedBox::new().width(800.).height(100.))
        .behavior(HitTestBehavior::Opaque)
        .exclude_from_semantics(true)
        .on_tap(move || raw.borrow_mut().push("raw pointer tap"));
    Semantics::new(button)
        .label(on_action)
        .container(true)
        .on_tap(move || spec.borrow_mut().push(on_action))
        .into()
}

fn scene(exclude_bottom: bool, calls: &Calls) -> Widget {
    let top = button("top", calls);
    let bottom = button("bottom", calls);
    let bottom = if exclude_bottom {
        ExcludeSemantics::new(bottom).into()
    } else {
        bottom
    };
    Directionality::new(
        TextDirection::Ltr,
        SemanticsDebugger::new(Column::new([top, bottom])),
    )
    .into()
}

fn frame(runtime: &mut Runtime, now: Instant) {
    runtime.run_frame_at(Constraints::tight(VIEW), now).unwrap();
}

fn contact(runtime: &mut Runtime, phase: PointerPhase, point: Offset, now: Instant) {
    runtime.handle_raw_pointer_event(RawPointerEvent::new(
        1,
        0,
        PointerDeviceKind::Touch,
        if phase == PointerPhase::Up {
            0
        } else {
            PRIMARY_POINTER_BUTTON
        },
        point,
        phase,
        now,
    ));
}

fn tap(runtime: &mut Runtime, at: Offset, start: Instant) {
    contact(runtime, PointerPhase::Down, at, start);
    contact(
        runtime,
        PointerPhase::Up,
        at,
        start + Duration::from_millis(5),
    );
}

#[test]
fn debugger_taps_dispatch_the_action_at_each_semantic_location() {
    let calls = Calls::default();
    let mut runtime = Runtime::new(scene(false, &calls)).unwrap();
    runtime.set_platform_semantics_enabled(false);
    let now = Instant::now();
    frame(&mut runtime, now);
    assert!(runtime.semantics_enabled());
    tap(
        &mut runtime,
        Offset::new(50., 50.),
        now + Duration::from_millis(50),
    );
    assert_eq!(*calls.borrow(), ["top"]);
    tap(
        &mut runtime,
        Offset::new(50., 150.),
        now + Duration::from_millis(450),
    );
    assert_eq!(*calls.borrow(), ["top", "bottom"]);
}

#[test]
fn a_debugger_tap_toggles_only_the_enabled_checkbox() {
    let checked = Rc::new(Cell::new(false));
    let value = checked.clone();
    let enabled = Semantics::new(SizedBox::new().width(800.).height(100.))
        .container(true)
        .checked(false)
        .enabled(true)
        .on_tap(move || value.set(!value.get()));
    let disabled = Semantics::new(SizedBox::new().width(800.).height(100.))
        .container(true)
        .checked(false)
        .enabled(false);
    let root = Directionality::new(
        TextDirection::Ltr,
        SemanticsDebugger::new(Column::new([enabled, disabled])),
    );
    let mut runtime = Runtime::new(root.into()).unwrap();
    let now = Instant::now();
    frame(&mut runtime, now);
    tap(
        &mut runtime,
        Offset::new(50., 50.),
        now + Duration::from_millis(50),
    );
    assert!(checked.get());
    checked.set(false);
    tap(
        &mut runtime,
        Offset::new(50., 150.),
        now + Duration::from_millis(450),
    );
    assert!(!checked.get());
}

#[test]
fn an_excluded_child_cannot_receive_a_raw_tap_through_the_debugger() {
    let calls = Calls::default();
    let mut runtime = Runtime::new(scene(true, &calls)).unwrap();
    let now = Instant::now();
    frame(&mut runtime, now);
    tap(
        &mut runtime,
        Offset::new(50., 50.),
        now + Duration::from_millis(50),
    );
    assert_eq!(*calls.borrow(), ["top"]);
    tap(
        &mut runtime,
        Offset::new(50., 150.),
        now + Duration::from_millis(450),
    );
    assert_eq!(*calls.borrow(), ["top"]);
}

#[test]
fn a_stationary_debugger_press_routes_the_long_press_semantic_action() {
    let calls = Calls::default();
    let tap_marker = calls.clone();
    let long_marker = calls.clone();
    let child = Semantics::new(SizedBox::new().width(800.).height(100.))
        .container(true)
        .label("long")
        .on_tap(move || tap_marker.borrow_mut().push("tap"))
        .on_long_press(move || long_marker.borrow_mut().push("long"));
    let mut runtime = Runtime::new(
        Directionality::new(
            TextDirection::Ltr,
            SemanticsDebugger::new(Column::new([child])),
        )
        .into(),
    )
    .unwrap();
    let now = Instant::now();
    frame(&mut runtime, now);
    let at = Offset::new(50., 50.);
    contact(
        &mut runtime,
        PointerPhase::Down,
        at,
        now + Duration::from_millis(50),
    );
    frame(&mut runtime, now + Duration::from_millis(400));
    assert!(calls.borrow().is_empty());
    frame(&mut runtime, now + Duration::from_millis(700));
    assert_eq!(*calls.borrow(), ["long"]);
    contact(
        &mut runtime,
        PointerPhase::Up,
        at,
        now + Duration::from_millis(710),
    );
    assert_eq!(*calls.borrow(), ["long"]);
}

fn fling(runtime: &mut Runtime, from: Offset, by: Offset, speed: f64, at: Instant) {
    // Flutter WidgetTester.fling: 51 positions with constant physical velocity.
    contact(runtime, PointerPhase::Down, from, at);
    let dt = 1_000_000. * f64::from(by.x.hypot(by.y)) / (50. * speed);
    let mut last_frame = 0.;
    for index in 0..=50 {
        let elapsed = dt * f64::from(index);
        contact(
            runtime,
            PointerPhase::Move,
            from + Offset::new(by.x * index as f32 / 50., by.y * index as f32 / 50.),
            at + Duration::from_micros(elapsed.round() as u64),
        );
        let next = elapsed + dt;
        if next - last_frame > 16_000. {
            frame(runtime, at + Duration::from_micros(next.trunc() as u64));
            last_frame = next;
        }
    }
    let end = at + Duration::from_micros((dt * 51.).round() as u64);
    contact(runtime, PointerPhase::Up, from + by, end);
    frame(runtime, end);
}

#[test]
fn debugger_vertical_pan_scrolls_a_semantic_page_and_ignores_horizontal_pan() {
    use incular_widgets::{ListView, ScrollController};

    let controller = ScrollController::new();
    let child_key = incular_widgets::internal::Key::from("semantic scroll row");
    let row = Widget::from(SizedBox::new().height(5000.)).with_key(child_key.clone());
    let wrapped = SemanticsDebugger::new(ListView::new([row]).controller(controller.clone()));
    let mut runtime =
        Runtime::new(Directionality::new(TextDirection::Ltr, wrapped).into()).unwrap();
    let now = Instant::now();
    frame(&mut runtime, now);
    let element = runtime.tree().element_with_key(&child_key).unwrap();
    assert_eq!(runtime.tree().element_bounds(element).unwrap().origin.y, 0.);
    let origin = Offset::new(400., 300.);
    for (step, (movement, expected)) in [
        (Offset::new(0., -200.), 480.),
        (Offset::new(200., 0.), 480.),
        (Offset::new(-200., 0.), 480.),
        (Offset::new(0., 200.), 0.),
    ]
    .into_iter()
    .enumerate()
    {
        fling(
            &mut runtime,
            origin,
            movement,
            200.,
            now + Duration::from_secs(2 * step as u64 + 1),
        );
        assert_eq!(controller.offset(), expected);
        assert!(
            (runtime.tree().element_bounds(element).unwrap().origin.y + expected).abs() < 0.001
        );
    }
}

#[test]
fn debugger_horizontal_fling_decrements_the_accessible_slider_by_one_step() {
    use incular_widgets::Center;
    use std::cell::Cell;
    let value = Rc::new(Cell::new(0.5_f64));
    let shared = value.clone();
    let node = Semantics::new(SizedBox::new().width(400.).height(100.))
        .container(true)
        .label("adjustable")
        .on_decrease(move || shared.set(shared.get() - 0.1));
    let widget = Directionality::new(
        TextDirection::Ltr,
        SemanticsDebugger::new(Center::new(node)),
    );
    let mut runtime = Runtime::new(widget.into()).unwrap();
    let now = Instant::now();
    frame(&mut runtime, now);
    fling(
        &mut runtime,
        Offset::new(400., 300.),
        Offset::new(-100., 0.),
        2000.,
        now + Duration::from_millis(20),
    );
    assert!((value.get() - 0.4).abs() < 1e-10);
}

/// Flutter marks the pointer's last position until a gesture has used it.
#[test]
fn a_disc_marks_the_press_until_its_action_ran() {
    use incular_rendering::{Brush, PaintCommand};

    let discs = |runtime: &mut Runtime, now| -> Vec<Offset> {
        let output = runtime.run_frame_at(Constraints::tight(VIEW), now).unwrap();
        let color = incular_core::Color::rgba(0, 0x90, 0xff, 0x7f);
        output
            .display_list
            .expanded()
            .commands()
            .iter()
            .filter_map(|command| match command {
                PaintCommand::RRect { rrect, brush } if *brush == Brush::Solid(color) => {
                    Some(rrect.rect.origin)
                }
                _ => None,
            })
            .collect()
    };
    let mut runtime = Runtime::new(scene(false, &Calls::default())).unwrap();
    let start = Instant::now();
    let at = |milliseconds| start + Duration::from_millis(milliseconds);
    assert!(discs(&mut runtime, at(0)).is_empty());
    let point = Offset::new(50., 50.);
    contact(&mut runtime, PointerPhase::Down, point, at(50));
    assert_eq!(discs(&mut runtime, at(60)), [Offset::new(40., 40.)]);
    contact(&mut runtime, PointerPhase::Up, point, at(70));
    assert!(discs(&mut runtime, at(80)).is_empty());
}
