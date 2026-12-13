use incular_config::{Alignment, Constraints};
use incular_core::{
    Color, InputEvent, Offset, PointerDeviceKind, PointerPhase, PointerSampleMetadata, Size,
    time::Instant,
};
use incular_runtime::Runtime;
use incular_widgets::{
    Align, Center, MouseRegion, RawTooltip, RawTooltipController, SizedBox, Widget, WidgetsApp,
};
use std::{cell::Cell, rc::Rc, time::Duration};

const CENTER: Offset = Offset::new(400., 300.);
const OUTSIDE: Offset = Offset::ZERO;
const OUTER: &str = "outer tooltip";
const INNER: &str = "inner tooltip";

fn frame(runtime: &mut Runtime, now: Instant) {
    runtime
        .run_frame_at(Constraints::tight(Size::new(800., 600.)), now)
        .unwrap();
}

fn mouse(runtime: &mut Runtime, phase: PointerPhase, position: Offset, now: Instant) {
    runtime.handle_input_at(
        InputEvent::PointerWithMetadata {
            pointer: 1,
            device: 1,
            kind: PointerDeviceKind::Mouse,
            buttons: 0,
            button: None,
            sample: PointerSampleMetadata::EMPTY,
            phase,
            position,
        },
        now,
    );
    frame(runtime, now);
}

fn popup(key: &'static str) -> Widget {
    Widget::box_(Size::new(60., 20.), Color::BLACK).with_key(key)
}

fn shown(runtime: &Runtime, key: &'static str) -> bool {
    runtime.tree().element_with_key(&key.into()).is_some()
}

#[test]
fn only_the_innermost_hovered_tooltip_opens_without_suppressing_ordinary_regions() {
    let transition = Rc::new(Cell::new((0, 0)));
    let inner = RawTooltip::with_animated_builder(SizedBox::new().width(25.).height(100.), |_| {
        popup(INNER)
    })
    .vertical_offset(68.);
    let outer = RawTooltip::with_animated_builder(
        SizedBox::square(100.).child(Align::new(Alignment::CENTER_RIGHT, inner)),
        |_| popup(OUTER),
    )
    .vertical_offset(68.);
    let outer = MouseRegion::new(outer)
        .on_enter({
            let transition = transition.clone();
            move |_| {
                let (enters, exits) = transition.get();
                transition.set((enters + 1, exits));
            }
        })
        .on_exit({
            let transition = transition.clone();
            move |_| {
                let (enters, exits) = transition.get();
                transition.set((enters, exits + 1));
            }
        });
    let mut runtime = Runtime::new(WidgetsApp::new(Center::new(outer)).into()).unwrap();
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    frame(&mut runtime, at(0));
    mouse(&mut runtime, PointerPhase::Move, OUTSIDE, at(1));
    assert_eq!(transition.get(), (0, 0));

    mouse(&mut runtime, PointerPhase::Move, CENTER, at(2));
    assert!(shown(&runtime, OUTER));
    mouse(
        &mut runtime,
        PointerPhase::Move,
        Offset::new(437.5, 300.),
        at(10),
    );
    frame(&mut runtime, at(510));
    frame(&mut runtime, at(586));
    assert!(!shown(&runtime, OUTER));
    assert!(shown(&runtime, INNER));
    assert_eq!(transition.get(), (1, 0));

    mouse(&mut runtime, PointerPhase::Move, CENTER, at(600));
    frame(&mut runtime, at(800));
    frame(&mut runtime, at(876));
    assert!(shown(&runtime, OUTER));
    assert!(!shown(&runtime, INNER));
    assert_eq!(transition.get(), (1, 0));

    mouse(&mut runtime, PointerPhase::Move, OUTSIDE, at(900));
    frame(&mut runtime, at(1000));
    frame(&mut runtime, at(1076));
    assert!(!shown(&runtime, OUTER));
    assert!(!shown(&runtime, INNER));
    assert_eq!(transition.get(), (1, 1));

    // An enter from outside hits both anchor bounds on the same packet.
    // The ordinary parent still sees that enter, but only the inner
    // tooltip can open. No pre-existing popup can affect hit ordering.
    mouse(
        &mut runtime,
        PointerPhase::Move,
        Offset::new(437.5, 300.),
        at(1200),
    );
    assert!(!shown(&runtime, OUTER));
    assert!(shown(&runtime, INNER));
    assert_eq!(transition.get(), (2, 1));
}

#[test]
fn hover_never_calls_on_triggered_and_dismiss_all_closes_the_stationary_bubble() {
    let calls = Rc::new(Cell::new(0));
    let tooltip = RawTooltip::with_animated_builder(SizedBox::square(100.), |_| popup(OUTER))
        .on_triggered({
            let calls = calls.clone();
            move || calls.set(calls.get() + 1)
        });
    let mut runtime = Runtime::new(WidgetsApp::new(Center::new(tooltip)).into()).unwrap();
    let start = Instant::now();
    let day = start + Duration::from_secs(24 * 60 * 60);
    frame(&mut runtime, start);
    mouse(&mut runtime, PointerPhase::Move, CENTER, start);
    frame(&mut runtime, day);
    assert!(shown(&runtime, OUTER));
    assert_eq!(calls.get(), 0);

    assert!(RawTooltipController::dismiss_all_at(day));
    frame(&mut runtime, day);
    frame(&mut runtime, day + Duration::from_millis(76));
    assert!(!shown(&runtime, OUTER));
    assert_eq!(calls.get(), 0);
}

#[test]
fn a_single_mouse_exit_waits_the_default_or_custom_dismiss_delay() {
    for delay in [None, Some(Duration::from_secs(1))] {
        let tooltip = RawTooltip::with_animated_builder(SizedBox::square(10.), |_| popup(OUTER));
        let tooltip = match delay {
            Some(delay) => tooltip.dismiss_delay(delay),
            None => tooltip,
        };
        let mut runtime = Runtime::new(WidgetsApp::new(Center::new(tooltip)).into()).unwrap();
        let start = Instant::now();
        frame(&mut runtime, start);
        mouse(&mut runtime, PointerPhase::Move, CENTER, start);
        let leave = start + Duration::from_secs(1);
        frame(&mut runtime, leave);
        assert!(shown(&runtime, OUTER));

        mouse(&mut runtime, PointerPhase::Move, OUTSIDE, leave);
        let deadline = leave + delay.unwrap_or(Duration::from_millis(100));
        frame(&mut runtime, deadline - Duration::from_millis(1));
        assert!(shown(&runtime, OUTER));
        frame(&mut runtime, deadline);
        frame(&mut runtime, deadline + Duration::from_millis(76));
        assert!(!shown(&runtime, OUTER));
    }
}

#[test]
fn the_popup_top_left_remains_hoverable_after_leaving_the_anchor() {
    let tooltip =
        RawTooltip::with_animated_builder(SizedBox::new().width(20.).height(10.), |_| popup(OUTER));
    let mut runtime = Runtime::new(WidgetsApp::new(Center::new(tooltip)).into()).unwrap();
    let start = Instant::now();
    let day = Duration::from_secs(24 * 60 * 60);
    frame(&mut runtime, start);
    mouse(&mut runtime, PointerPhase::Move, OUTSIDE, start);
    mouse(
        &mut runtime,
        PointerPhase::Move,
        CENTER,
        start + Duration::from_millis(1),
    );
    frame(&mut runtime, start + day);
    let popup = runtime.tree().element_with_key(&OUTER.into()).unwrap();
    let edge = runtime.tree().element_bounds(popup).unwrap().origin;
    assert!(
        edge.x < CENTER.x - 10.,
        "the popup edge is not part of the anchor"
    );

    mouse(
        &mut runtime,
        PointerPhase::Move,
        edge,
        start + day + Duration::from_millis(1),
    );
    frame(&mut runtime, start + day * 2);
    assert!(shown(&runtime, OUTER));
    mouse(&mut runtime, PointerPhase::Move, OUTSIDE, start + day * 2);
    frame(&mut runtime, start + day * 2 + Duration::from_millis(100));
    frame(&mut runtime, start + day * 2 + Duration::from_millis(176));
    assert!(!shown(&runtime, OUTER));
}
