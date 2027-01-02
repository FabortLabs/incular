//! Run an offline example of the controller API using the deterministic fake.
use incular_animation::scheduler::{begin_frame, end_frame};
use incular_gamepad::{
    Button, ButtonState,
    fake::{FakeGamepads, FakePad},
};
fn main() {
    let fake = FakeGamepads::new();
    let _listen = fake.subscribe(|frame| {
        let frame = frame.expect("fake backend");
        for event in &frame.events {
            println!("{event:?}");
        }
    });
    let mut pad = FakePad::new(1, "Demo");
    pad.buttons[Button::South as usize] = Some(ButtonState {
        value: 0.,
        pressed: false,
    });
    fake.set_pads(vec![pad.clone()], 0);
    let now = incular_core::time::Instant::now();
    begin_frame(now);
    end_frame(now);
    pad.buttons[Button::South as usize] = Some(ButtonState {
        value: 1.,
        pressed: true,
    });
    fake.set_pads(vec![pad], 0);
    let next = now + std::time::Duration::from_millis(16);
    begin_frame(next);
    end_frame(next);
}
