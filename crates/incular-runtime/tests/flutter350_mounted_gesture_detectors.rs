//! Routed Flutter GestureDetector behavior across raw pointer and widget boundaries.

use std::{cell::Cell, rc::Rc, time::Duration};

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Offset, PointerPhase, Size, time::Instant};
use incular_runtime::Runtime;
use incular_widgets::{
    Center, Container, Directionality, GestureDetector, HitTestBehavior, Listener, Padding,
    SizedBox, Stack, Widget,
};
use incular_widgets::{PointerDeviceKind, RawPointerEvent};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

fn frame(runtime: &mut Runtime) {
    runtime.run_frame(Constraints::tight(VIEW)).unwrap();
}

fn scene(child: impl Into<Widget>) -> Widget {
    Directionality::new(TextDirection::Ltr, child).into()
}

fn mouse_click(runtime: &mut Runtime, buttons: u32) {
    let base = Instant::now();
    for (phase, delay, active) in [(PointerPhase::Down, 0, buttons), (PointerPhase::Up, 30, 0)] {
        let event = RawPointerEvent::new(
            1,
            0,
            PointerDeviceKind::Mouse,
            active,
            Offset::new(10., 10.),
            phase,
            base + Duration::from_millis(delay),
        )
        .with_button(Some(buttons));
        let _ = runtime.handle_raw_pointer_event(event);
    }
}

fn tap(
    detector: GestureDetector,
    buttons: u32,
    did_tap: &Rc<Cell<bool>>,
    tertiary_on_down: bool,
) -> GestureDetector {
    let did_tap = did_tap.clone();
    match (buttons, tertiary_on_down) {
        (1, _) => detector.on_tap(move || did_tap.set(true)),
        (2, _) => detector.on_secondary_tap(move || did_tap.set(true)),
        (4, true) => detector.on_tertiary_tap_down(move |_| did_tap.set(true)),
        (4, false) => detector.on_tertiary_tap_up(move |_| did_tap.set(true)),
        _ => unreachable!("Flutter ButtonVariant"),
    }
}

#[test]
fn front_detector_default_and_explicit_policies_route_all_three_button_classes() {
    for buttons in [1, 2, 4] {
        let did_down = Rc::new(Cell::new(false));
        let did_tap = Rc::new(Cell::new(false));
        let widget = |behavior| {
            let behind = Listener::new(Widget::box_(
                Size::new(100., 100.),
                Color::from_argb32(0xff00ff00),
            ))
            .on_pointer_down({
                let did_down = did_down.clone();
                move |_| did_down.set(true)
            });
            let mut front = tap(GestureDetector::default(), buttons, &did_tap, true);
            if let Some(behavior) = behavior {
                front = front.behavior(behavior);
            }
            scene(Stack::new([
                Widget::from(behind),
                SizedBox::square(100.).child(front).into(),
            ]))
        };
        let mut runtime = Runtime::new(widget(None)).unwrap();
        let root = runtime.tree().root().unwrap();
        for (behavior, expected) in [
            (None, (true, true)),
            (Some(HitTestBehavior::DeferToChild), (true, false)),
            (Some(HitTestBehavior::Opaque), (false, true)),
            (Some(HitTestBehavior::Translucent), (true, true)),
        ] {
            runtime.schedule_update(root, widget(behavior)).unwrap();
            frame(&mut runtime);
            did_down.set(false);
            did_tap.set(false);
            mouse_click(&mut runtime, buttons);
            assert_eq!(
                (did_down.get(), did_tap.get()),
                expected,
                "{buttons} {behavior:?}"
            );
        }
    }
}

#[test]
fn empty_detector_fills_loose_center_but_empty_container_defers_hits() {
    for buttons in [1, 2, 4] {
        let hit = Rc::new(Cell::new(false));
        let mut runtime =
            Runtime::new(Center::new(tap(GestureDetector::default(), buttons, &hit, false)).into())
                .unwrap();
        frame(&mut runtime);
        assert!(!hit.get());
        mouse_click(&mut runtime, buttons);
        assert!(hit.get(), "{buttons}");

        hit.set(false);
        let mut runtime = Runtime::new(
            Center::new(tap(
                GestureDetector::new(Container::new()),
                buttons,
                &hit,
                false,
            ))
            .into(),
        )
        .unwrap();
        frame(&mut runtime);
        mouse_click(&mut runtime, 1);
        mouse_click(&mut runtime, buttons); // adjacent control for all real buttons
        assert!(!hit.get(), "{buttons}");
    }
}

#[test]
fn equivalent_gesture_detector_updates_retain_the_render_object() {
    for buttons in [1, 2, 4] {
        let hit = Rc::new(Cell::new(false));
        let widget = || {
            Widget::from(Center::new(
                Widget::from(tap(
                    GestureDetector::new(Container::new()),
                    buttons,
                    &hit,
                    false,
                ))
                .with_key("detector"),
            ))
        };
        let mut runtime = Runtime::new(widget()).unwrap();
        frame(&mut runtime);
        let node = |rt: &Runtime| {
            let element = rt.tree().element_with_key(&"detector".into()).unwrap();
            (element, rt.tree().render_id(element).unwrap())
        };
        let before = node(&runtime);
        runtime
            .schedule_update(runtime.tree().root().unwrap(), widget())
            .unwrap();
        frame(&mut runtime);
        assert_eq!(before, node(&runtime), "{buttons}");
    }
}

#[test]
fn pan_end_reports_last_position_in_global_and_padded_local_coordinates() {
    let accumulated = Rc::new(Cell::new(Offset::new(10., 10.)));
    let end = Rc::new(Cell::new(None));
    let detector = GestureDetector::new(Widget::box_(VIEW, Color::from_argb32(0xff00ff00)))
        .on_pan_start(|_| {})
        .on_pan_update({
            let accumulated = accumulated.clone();
            move |details| accumulated.set(accumulated.get() + details.delta)
        })
        .on_pan_end({
            let end = end.clone();
            move |details| end.set(Some((details.local_position, details.global_position)))
        });
    let mut runtime = Runtime::new(Padding::all(10., detector).into()).unwrap();
    frame(&mut runtime);
    let time = Instant::now();
    for (phase, delay, at) in [
        (PointerPhase::Down, 0, (20., 20.)),
        (PointerPhase::Move, 10, (35., 40.)),
        (PointerPhase::Move, 20, (40., 46.666668)),
        (PointerPhase::Move, 25, (50., 60.)),
        (PointerPhase::Up, 30, (50., 60.)),
    ] {
        let active = if phase == PointerPhase::Up { 0 } else { 1 };
        let _ = runtime.handle_raw_pointer_event(RawPointerEvent::new(
            1,
            0,
            PointerDeviceKind::Touch,
            active,
            Offset::new(at.0, at.1),
            phase,
            time + Duration::from_millis(delay),
        ));
    }
    let (local, global) = end.get().expect("pan completed");
    assert_eq!(local, accumulated.get());
    assert_eq!(global, Offset::new(50., 60.));
    assert_eq!(global, local + Offset::new(10., 10.));
}
