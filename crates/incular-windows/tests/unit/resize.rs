use super::{Instant, OnceCell, ResizeFlush, mpsc};
use std::time::Duration;

#[test]
fn a_stalled_flush_is_bounded_and_cannot_acknowledge_the_next_frame() {
    let (worker, requests) = mpsc::sync_channel(1);
    let flush = ResizeFlush(OnceCell::from(Some(worker)));
    flush.wait_until(Instant::now());
    assert!(requests.try_recv().is_err());

    let end = Instant::now() + Duration::from_millis(10);
    flush.wait_until(end);
    assert!(Instant::now() >= end);
    assert!(end.elapsed() < Duration::from_secs(2));
    let (_, late) = requests.try_recv().unwrap();
    let responder = std::thread::spawn(move || {
        let (_, current) = requests.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(late.send(()).is_err());
        current.send(()).unwrap();
    });
    flush.wait_until(Instant::now() + Duration::from_secs(5));
    responder.join().unwrap();
}
