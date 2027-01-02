use incular_animation::scheduler::{begin_frame, end_frame, transient_callback_count};
use incular_core::time::Instant;
use incular_gamepad::{
    Axis, Button, ButtonState, DeviceError, Event, Frame,
    fake::{FakeGamepads, FakePad},
};
use std::{cell::RefCell, rc::Rc, time::Duration};

fn tick(now: &mut Instant) {
    *now += Duration::from_millis(16);
    begin_frame(*now);
    end_frame(*now);
}
fn pad(key: u64, pressed: bool) -> FakePad {
    let mut pad = FakePad::new(key, "Controller");
    pad.buttons[Button::South as usize] = Some(ButtonState {
        value: f32::from(pressed),
        pressed,
    });
    pad
}
fn setup(fake: &FakeGamepads) -> (incular_gamepad::Subscription, Rc<RefCell<Vec<Frame>>>) {
    let frames = Rc::new(RefCell::new(Vec::new()));
    let output = frames.clone();
    let sub = fake.subscribe(move |result| output.borrow_mut().push(result.unwrap().clone()));
    (sub, frames)
}
#[test]
fn one_poll_per_frame_for_all_listeners_and_no_work_without_them() {
    let fake = FakeGamepads::new();
    let mut now = Instant::now();
    let before = transient_callback_count();
    tick(&mut now);
    assert_eq!(fake.poll_count(), 0);
    let (a, first) = setup(&fake);
    let (b, second) = setup(&fake);
    fake.set_pads(vec![pad(1, false)], 0);
    tick(&mut now);
    assert_eq!(fake.poll_count(), 1);
    assert_eq!(*first.borrow(), *second.borrow());
    drop(a);
    tick(&mut now);
    assert_eq!(fake.poll_count(), 2);
    assert_eq!(first.borrow().len(), 1);
    assert_eq!(second.borrow().len(), 2);
    drop(b);
    assert_eq!(transient_callback_count(), before);
    tick(&mut now);
    assert_eq!(fake.poll_count(), 2);
}
#[test]
fn exact_edges_and_identity_across_visibility_and_reconnect() {
    let fake = FakeGamepads::new();
    let (_sub, frames) = setup(&fake);
    let mut now = Instant::now();
    fake.set_pads(vec![pad(8, true)], 0);
    tick(&mut now);
    let id = frames.borrow()[0].pads[0].id;
    assert_eq!(frames.borrow()[0].events, [Event::Connected(id)]);
    tick(&mut now);
    assert!(frames.borrow()[1].events.is_empty());
    fake.set_pads(vec![pad(8, false)], 0);
    tick(&mut now);
    assert_eq!(
        frames.borrow()[2].events,
        [Event::Released(id, Button::South)]
    );
    fake.set_pads(vec![pad(8, true)], 0);
    tick(&mut now);
    assert_eq!(
        frames.borrow()[3].events,
        [Event::Pressed(id, Button::South)]
    );
    fake.set_visible(false);
    fake.set_pads(vec![pad(8, false)], 0);
    tick(&mut now);
    assert_eq!(fake.poll_count(), 4);
    fake.set_visible(true);
    tick(&mut now);
    assert_eq!(frames.borrow()[4].pads[0].id, id);
    assert!(frames.borrow()[4].events.is_empty());
    fake.set_pads(vec![], 0);
    tick(&mut now);
    assert_eq!(frames.borrow()[5].events, [Event::Disconnected(id)]);
    fake.set_pads(vec![pad(8, true)], 0);
    tick(&mut now);
    let new = frames.borrow()[6].pads[0].id;
    assert_ne!(new, id);
    assert_eq!(frames.borrow()[6].events, [Event::Connected(new)]);
}
#[test]
fn sanitize_nonfinite_and_invalid_values_and_duplicate_devices() {
    let fake = FakeGamepads::new();
    let (_sub, frames) = setup(&fake);
    let mut p = pad(3, false);
    p.axes = [Some(f32::NAN), Some(5.), Some(-5.), None];
    p.buttons[1] = Some(ButtonState {
        value: f32::INFINITY,
        pressed: true,
    });
    p.buttons[2] = Some(ButtonState {
        value: 10.,
        pressed: true,
    });
    fake.set_pads(vec![p.clone(), p], 2);
    let mut now = Instant::now();
    tick(&mut now);
    let frames = frames.borrow();
    assert_eq!(frames[0].unmapped, 2);
    let pad = &frames[0].pads[0];
    assert_eq!(frames[0].pads.len(), 1);
    assert_eq!(pad.axis(Axis::LeftX), None);
    assert_eq!(pad.axis(Axis::LeftY), Some(1.));
    assert_eq!(pad.axis(Axis::RightX), Some(-1.));
    assert_eq!(pad.button(Button::East), None);
    assert_eq!(pad.button(Button::West).unwrap().value, 1.);
}
#[test]
fn unsupported_is_typed_and_stops_polling_until_retried() {
    let fake = FakeGamepads::new();
    fake.set_unsupported(true);
    let errors = Rc::new(RefCell::new(Vec::new()));
    let copy = errors.clone();
    let _sub = fake.subscribe(move |answer| {
        if let Err(error) = answer {
            copy.borrow_mut().push(error.clone());
        }
    });
    let mut now = Instant::now();
    tick(&mut now);
    tick(&mut now);
    assert_eq!(fake.poll_count(), 1);
    assert_eq!(*errors.borrow(), [DeviceError::Unsupported]);
}
#[test]
fn joining_an_active_hub_establishes_baseline_without_false_edge() {
    let fake = FakeGamepads::new();
    let (_a, frames) = setup(&fake);
    let mut now = Instant::now();
    fake.set_pads(vec![pad(1, false)], 0);
    tick(&mut now);
    let id = frames.borrow()[0].pads[0].id;
    let (_b, joined) = setup(&fake);
    fake.set_pads(vec![pad(1, true)], 0);
    tick(&mut now);
    assert_eq!(
        frames.borrow()[1].events,
        [Event::Pressed(id, Button::South)]
    );
    assert_eq!(joined.borrow()[0].events, [Event::Connected(id)]);
}

#[test]
fn failing_subscriber_is_reported_once_and_other_receives_frame() {
    use incular_core::FlutterError;
    use std::cell::Cell;
    let fake = FakeGamepads::new();
    let failed = Rc::new(Cell::new(false));
    let once = failed.clone();
    let _bad = fake.subscribe(move |_| {
        if !once.replace(true) {
            panic!("controller callback failure");
        }
    });
    let (_good, frames) = setup(&fake);
    let errors = Rc::new(Cell::new(0));
    let seen = errors.clone();
    let mut now = Instant::now();
    FlutterError::with_error_handler(
        move |_| seen.set(seen.get() + 1),
        || {
            tick(&mut now);
            tick(&mut now);
        },
    );
    assert_eq!(errors.get(), 1);
    assert_eq!(frames.borrow().len(), 2);
}

#[test]
fn a_reopened_backend_cannot_reuse_the_previous_connection_identity() {
    let fake = FakeGamepads::new();
    let frames = Rc::new(RefCell::new(Vec::<Frame>::new()));
    let received = frames.clone();
    let _first = fake.subscribe(move |result| {
        if let Ok(frame) = result {
            received.borrow_mut().push(frame.clone());
        }
    });
    let mut now = Instant::now();
    fake.set_pads(vec![pad(1, false)], 0);
    tick(&mut now);
    let old = frames.borrow()[0].pads[0].id;
    // An unsupported source is destroyed. A reopened native source may
    // start its opaque key sequence from the beginning for different pads.
    fake.set_unsupported(true);
    tick(&mut now);
    fake.set_unsupported(false);
    let mut replacement = pad(1, true);
    replacement.name = "Another controller".into();
    fake.set_pads(vec![replacement], 0);
    let (_new, joined) = setup(&fake);
    tick(&mut now);
    let frames = frames.borrow();
    let frame = &frames[1];
    let new = frame.pads[0].id;
    assert_ne!(new, old);
    assert!(frame.events.contains(&Event::Disconnected(old)));
    assert!(frame.events.contains(&Event::Connected(new)));
    assert_eq!(frame.events.len(), 2);
    assert_eq!(joined.borrow()[0].events, [Event::Connected(new)]);
}

#[test]
fn last_listener_drop_retires_the_fake_backend_namespace_too() {
    let fake = FakeGamepads::new();
    let (first, frames) = setup(&fake);
    let mut now = Instant::now();
    fake.set_pads(vec![pad(1, false)], 0);
    tick(&mut now);
    let old = frames.borrow()[0].pads[0].id;
    drop(first);
    fake.set_pads(vec![pad(1, true)], 0);
    let (_second, frames) = setup(&fake);
    tick(&mut now);
    let frames = frames.borrow();
    let new = frames[0].pads[0].id;
    assert_ne!(new, old);
    assert_eq!(frames[0].events, [Event::Connected(new)]);
}
