use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::Constraints;
use incular_core::{Offset, PointerPhase, Size, time::Instant};
use incular_gestures::{
    ButtonGestureCallbacks, GestureCallbacks, GestureRecognizerFactoryWithHandlers,
    PointerDeviceKind, RawPointerEvent, TapGestureRecognizer,
};
use incular_widgets::{HitTestBehavior, RawGestureDetector, SizedBox, internal::WidgetTree};

type Trace = Rc<RefCell<Vec<(&'static str, &'static str)>>>;

fn callbacks(trace: &Trace, button: &'static str) -> ButtonGestureCallbacks {
    let (down, up, cancel) = (trace.clone(), trace.clone(), trace.clone());
    ButtonGestureCallbacks {
        on_tap_down: Some(Rc::new(move |_| down.borrow_mut().push((button, "down")))),
        on_tap_up: Some(Rc::new(move |_| up.borrow_mut().push((button, "up")))),
        on_tap_cancel: Some(Rc::new(move || {
            cancel.borrow_mut().push((button, "cancel"))
        })),
        ..Default::default()
    }
}

#[test]
fn each_exact_mouse_mask_uses_its_own_raw_tap_callbacks() {
    let trace = Trace::default();
    let tap = GestureRecognizerFactoryWithHandlers::new(
        {
            let trace = trace.clone();
            move || {
                let primary = callbacks(&trace, "primary");
                TapGestureRecognizer::new(GestureCallbacks {
                    on_tap_down: primary.on_tap_down,
                    on_tap_up: primary.on_tap_up,
                    on_tap_cancel: primary.on_tap_cancel,
                    secondary: callbacks(&trace, "secondary"),
                    tertiary: callbacks(&trace, "tertiary"),
                    ..Default::default()
                })
            }
        },
        |_| {},
    );
    let mut tree = WidgetTree::new();
    tree.mount(
        RawGestureDetector::new(SizedBox::square(100.))
            .gesture(tap)
            .behavior(HitTestBehavior::Opaque)
            .into(),
    )
    .unwrap();
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .unwrap();
    let first = Instant::now();
    let sample = |tree: &mut WidgetTree, pointer, delay, phase, buttons| {
        tree.dispatch_raw_pointer(RawPointerEvent::new(
            pointer,
            0,
            PointerDeviceKind::Mouse,
            buttons,
            Offset::new(50., 50.),
            phase,
            first + Duration::from_millis(delay),
        ));
    };
    for (i, (mask, button)) in [
        (2, "secondary"),
        (1, "primary"),
        (4, "tertiary"),
        (1, "primary"),
    ]
    .into_iter()
    .enumerate()
    {
        for (offset, (phase, terminal)) in
            [(PointerPhase::Up, "up"), (PointerPhase::Cancel, "cancel")]
                .into_iter()
                .enumerate()
        {
            let id = (i * 2 + offset + 1) as u64;
            let delay = id * 30;
            sample(&mut tree, id, delay, PointerPhase::Down, mask);
            assert_eq!(trace.borrow().as_slice(), [(button, "down")]);
            sample(&mut tree, id, delay + 10, phase, 0);
            assert_eq!(trace.take(), [(button, "down"), (button, terminal)]);
        }
    }
    sample(&mut tree, 9, 280, PointerPhase::Down, 3);
    assert!(!tree.pump_gesture_timers(first + Duration::from_millis(390)));
    sample(&mut tree, 9, 400, PointerPhase::Up, 0);
    assert!(trace.borrow().is_empty(), "a chord is not a Flutter tap");
}
