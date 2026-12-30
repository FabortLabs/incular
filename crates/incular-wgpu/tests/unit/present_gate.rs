use super::{HOLD_LIMIT, PresentGate};
use std::time::{Duration, Instant};

const SOON: Duration = Duration::from_secs(5);

#[test]
fn an_armed_gate_holds_one_finished_frame_until_it_opens() {
    let gate = PresentGate::default();
    gate.pass(|| {});
    gate.arm();
    assert!(!gate.is_holding());
    std::thread::scope(|scope| {
        let frame = scope.spawn(|| gate.pass(|| {}));
        assert!(gate.wait_until_holding(Instant::now() + SOON));
        assert!(gate.is_holding() && !frame.is_finished());
        gate.open();
    });
    assert!(!gate.is_holding());
    let start = Instant::now();
    gate.pass(|| {});
    assert!(start.elapsed() < HOLD_LIMIT);
}

#[test]
fn a_forgotten_gate_opens_by_itself() {
    let gate = PresentGate::default();
    gate.arm();
    let start = Instant::now();
    gate.pass(|| {});
    assert!(start.elapsed() >= HOLD_LIMIT);
    assert!(!gate.is_holding());
}

#[test]
fn waiting_ends_at_the_deadline_or_when_no_frame_will_come() {
    let gate = PresentGate::default();
    gate.arm();
    assert!(!gate.wait_until_holding(Instant::now() + Duration::from_millis(5)));
    std::thread::scope(|scope| {
        scope.spawn(|| gate.open());
        let start = Instant::now();
        assert!(!gate.wait_until_holding(start + SOON));
        assert!(start.elapsed() < SOON);
    });
}
