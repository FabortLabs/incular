use incular_core::time::{Duration, Instant};
use incular_host::FramePacer;
use incular_platform::{FrameRate, FrameRatePreference as Rate, WindowOptions};

fn cap(hz: u16) -> Rate {
    Rate::AtMost(FrameRate::new(hz).unwrap())
}

#[test]
fn rates_are_validated_and_default_is_automatic() {
    assert!(FrameRate::new(0).is_err());
    assert!(FrameRate::new(1001).is_err());
    assert_eq!(FrameRate::new(1).unwrap().hz(), 1);
    assert_eq!(FrameRate::new(1000).unwrap().hz(), 1000);
    assert_eq!(WindowOptions::default().frame_rate, Rate::Automatic);
    assert!(cap(30).supported(false));
    assert!(!Rate::Exactly(FrameRate::new(60).unwrap()).supported(false));
    assert!(Rate::Exactly(FrameRate::new(60).unwrap()).supported(true));
}

#[test]
fn regular_display_callbacks_admit_only_every_other_frame() {
    for (display, cap_hz) in [(60, 30), (120, 60)] {
        let mut pacer = FramePacer::new(cap(cap_hz));
        let start = Instant::now();
        let mut frames = 0;
        // Round display ticks up to the integer nanosecond.
        for tick in 0..display * 10 {
            let at = start + Duration::from_nanos((tick * 1_000_000_000u64).div_ceil(display));
            if pacer.wait_until(at, true, false).is_none() {
                frames += 1;
                pacer.admitted(at);
            }
        }
        assert!(
            (cap_hz * 10 - 1..=cap_hz * 10).contains(&frames),
            "{display}: {frames}"
        );
    }
}

#[test]
fn late_frames_keep_phase_and_missed_periods_do_not_replay() {
    let start = Instant::now();
    let mut pacer = FramePacer::new(cap(30));
    pacer.admitted(start);
    let deadline = pacer.wait_until(start, true, false).unwrap();
    let late = deadline + Duration::from_millis(4);
    pacer.admitted(late);
    let next = pacer.wait_until(late, true, false).unwrap();
    assert_eq!(next - deadline, Duration::from_nanos(33_333_334));
    let resumed = start + Duration::from_secs(20);
    assert_eq!(pacer.wait_until(resumed, true, false), None);
    pacer.admitted(resumed);
    assert_eq!(
        pacer.wait_until(resumed, true, false),
        Some(resumed + Duration::from_nanos(33_333_334))
    );
}

#[test]
fn urgent_work_idle_hidden_and_preference_changes_do_not_wait() {
    let now = Instant::now();
    let mut a = FramePacer::new(cap(1));
    let mut b = FramePacer::new(cap(120));
    a.admitted(now);
    b.admitted(now);
    let soon = now + Duration::from_millis(10);
    assert!(a.wait_until(soon, true, false).is_some());
    assert_eq!(b.wait_until(soon, true, false), None);
    assert_eq!(a.wait_until(soon, true, true), None);
    assert_eq!(a.wait_until(soon, false, false), None);
    a.admitted(soon);
    assert_eq!(
        a.wait_until(soon, true, false),
        Some(soon + Duration::from_secs(1))
    );
    a.reset();
    assert_eq!(a.wait_until(soon, true, false), None);
    a.admitted(soon);
    a.set_preference(cap(60));
    assert_eq!(a.wait_until(soon, true, false), None);
    a.set_preference(Rate::Automatic);
    a.admitted(soon);
    assert_eq!(a.wait_until(soon, true, false), None);
    a.set_preference(Rate::Exactly(FrameRate::new(24).unwrap()));
    a.admitted(soon);
    // Exact also caps scheduled work in case the OS chooses a faster panel mode.
    assert_eq!(
        a.wait_until(soon, true, false),
        Some(soon + Duration::from_nanos(41_666_667))
    );
}

#[test]
fn native_votes_only_while_visible_active_and_supported() {
    let mut pacer = FramePacer::new(cap(30));
    assert_eq!(
        pacer.native_preference(true, true, false, false),
        Rate::Automatic
    );
    assert_eq!(pacer.native_preference(true, true, true, false), cap(30));
    assert_eq!(pacer.native_preference(true, true, false, true), cap(30));
    assert_eq!(
        pacer.native_preference(true, false, true, true),
        Rate::Automatic
    );
    assert_eq!(
        pacer.native_preference(false, true, true, true),
        Rate::Automatic
    );
    let exact = Rate::Exactly(FrameRate::new(60).unwrap());
    pacer.set_preference(exact);
    assert_eq!(pacer.native_preference(true, true, true, true), exact);
    assert_eq!(
        pacer.native_preference(true, true, false, false),
        Rate::Automatic
    );
}
