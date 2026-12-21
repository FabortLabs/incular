use super::*;

#[test]
fn burst_is_bounded_and_can_be_reclaimed_off_the_recording_thread() {
    let mut spares = std::thread::spawn(|| {
        let scope = ScratchScope::enter(Spares::default());
        for _ in 0..48 {
            recycle(Vec::with_capacity(1024));
        }
        // A second vector family shares the first family's envelope.
        SPARES.with_borrow_mut(|slot| {
            let s = slot.as_mut().unwrap();
            for _ in 0..MAX_SPARES {
                keep(&mut s.lines, &mut s.payload_bytes, Vec::with_capacity(1024));
            }
        });
        let isolated = ScratchScope::enter(Spares::default());
        assert_eq!(batch_list().capacity(), 0);
        assert_eq!(isolated.finish().bytes(), 0);
        assert!(batch_list().capacity() >= 1024);
        scope.finish()
    })
    .join()
    .unwrap();
    let before = spares.bytes();
    assert!(spares.payload_bytes <= MAX_PAYLOAD_BYTES);
    assert!(before > IDLE_PAYLOAD_BYTES);
    assert_eq!(spares.trim_idle(), before - spares.bytes());
    assert!(spares.payload_bytes <= IDLE_PAYLOAD_BYTES);
    let remaining = spares.bytes();
    assert!(remaining > 0, "small warm vectors survive");
    assert_eq!(spares.trim_idle(), 0);
}
