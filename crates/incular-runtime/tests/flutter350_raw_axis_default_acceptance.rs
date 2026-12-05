//! Mounted raw drag arbitration versus Flutter 3.50.0's monodrag recognizer.
use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::Constraints;
use incular_core::{
    DragStartBehavior, InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
    PointerSampleMetadata, Size, time::Instant,
};
use incular_gestures::{
    GestureCallbacks, GestureRecognizerFactoryWithHandlers, PanGestureRecognizer,
};
use incular_runtime::Runtime;
use incular_widgets::{GestureDetector, HitTestBehavior, RawGestureDetector, SizedBox, Widget};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Callback {
    Start(Offset),
    Update(Offset),
    End,
    Cancel,
}

const DOWN: Offset = Offset::new(100., 100.);

struct Mounted {
    runtime: Runtime,
    log: Rc<RefCell<Vec<Callback>>>,
    base: Instant,
}

impl Mounted {
    fn new(behavior: DragStartBehavior, only_threshold: bool, compete_with_tap: bool) -> Self {
        let log = Rc::new(RefCell::new(Vec::new()));
        let starts = log.clone();
        let updates = log.clone();
        let ends = log.clone();
        let cancels = log.clone();
        let callbacks = GestureCallbacks {
            drag_start_behavior: behavior,
            only_accept_drag_on_threshold: only_threshold,
            on_pan_start: Some(Rc::new(move |details| {
                starts
                    .borrow_mut()
                    .push(Callback::Start(details.global_position));
            })),
            on_pan_update: Some(Rc::new(move |details| {
                updates.borrow_mut().push(Callback::Update(details.delta));
            })),
            on_pan_end: Some(Rc::new(move |_| ends.borrow_mut().push(Callback::End))),
            on_pan_cancel: Some(Rc::new(move || cancels.borrow_mut().push(Callback::Cancel))),
            ..GestureCallbacks::default()
        };
        let detector = RawGestureDetector::new(SizedBox::square(200.))
            .behavior(HitTestBehavior::Opaque)
            .gesture(GestureRecognizerFactoryWithHandlers::new(
                PanGestureRecognizer::default,
                move |pan| pan.set_callbacks(callbacks.clone()),
            ));
        let root: Widget = if compete_with_tap {
            GestureDetector::new(detector).on_tap(|| {}).into()
        } else {
            detector.into()
        };
        let mut mounted = Self {
            runtime: Runtime::new(root).unwrap(),
            log,
            base: Instant::now(),
        };
        mounted.frame(0);
        mounted
    }

    fn frame(&mut self, millis: u64) {
        self.runtime
            .run_frame_at(
                Constraints::tight(Size::new(200., 200.)),
                self.base + Duration::from_millis(millis),
            )
            .unwrap();
    }

    fn send(&mut self, pointer: u64, phase: PointerPhase, position: Offset, millis: u64) {
        self.runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer,
                device: 1,
                kind: PointerDeviceKind::Touch,
                phase,
                position,
                buttons: if matches!(phase, PointerPhase::Down | PointerPhase::Move) {
                    PRIMARY_POINTER_BUTTON
                } else {
                    0
                },
                button: matches!(phase, PointerPhase::Down | PointerPhase::Up)
                    .then_some(PRIMARY_POINTER_BUTTON),
                sample: PointerSampleMetadata::default(),
            },
            self.base + Duration::from_millis(millis),
        );
    }

    fn take(&self) -> Vec<Callback> {
        self.log.take()
    }
}

#[test]
fn the_only_raw_pan_wins_before_tiny_movement() {
    let mut m = Mounted::new(DragStartBehavior::Start, false, false);
    m.send(1, PointerPhase::Down, DOWN, 1);
    m.frame(2);
    assert_eq!(m.take(), [Callback::Start(DOWN)]);
    m.send(1, PointerPhase::Move, Offset::new(101., 102.), 3);
    assert_eq!(m.take(), [Callback::Update(Offset::new(1., 2.))]);
    m.send(1, PointerPhase::Up, Offset::new(101., 102.), 4);
    assert_eq!(m.take(), [Callback::End]);
}

#[test]
fn the_raw_pan_remaining_after_tap_loss_honors_both_start_policies() {
    for behavior in [DragStartBehavior::Start, DragStartBehavior::Down] {
        let mut m = Mounted::new(behavior, false, true);
        m.send(1, PointerPhase::Down, DOWN, 1);
        m.frame(2);
        assert!(m.take().is_empty());
        m.send(1, PointerPhase::Move, Offset::new(125., 100.), 3);
        m.frame(4);
        let expected = if behavior == DragStartBehavior::Start {
            vec![Callback::Start(Offset::new(125., 100.))]
        } else {
            vec![
                Callback::Start(DOWN),
                Callback::Update(Offset::new(25., 0.)),
            ]
        };
        assert_eq!(m.take(), expected, "{behavior:?}");
        m.send(1, PointerPhase::Move, Offset::new(126., 102.), 5);
        assert_eq!(m.take(), [Callback::Update(Offset::new(1., 2.))]);
        m.send(1, PointerPhase::Up, Offset::new(126., 102.), 6);
        assert_eq!(m.take(), [Callback::End]);
    }
}

#[test]
fn explicit_threshold_defers_callbacks_even_when_the_raw_pan_won() {
    let mut m = Mounted::new(DragStartBehavior::Start, true, false);
    m.send(1, PointerPhase::Down, DOWN, 1);
    m.frame(2);
    m.send(1, PointerPhase::Move, Offset::new(101., 102.), 3);
    assert!(m.take().is_empty());
    m.send(1, PointerPhase::Move, Offset::new(141., 102.), 4);
    assert_eq!(m.take(), [Callback::Start(Offset::new(141., 102.))]);
    m.send(1, PointerPhase::Move, Offset::new(142., 104.), 5);
    assert_eq!(m.take(), [Callback::Update(Offset::new(1., 2.))]);
    m.send(1, PointerPhase::Cancel, Offset::new(142., 104.), 6);
    assert_eq!(m.take(), [Callback::End]);
}
