//! Readers that wait on another thread's in-flight structured parse share
//! its result, and only a genuine wait cycle is reported as one.

use std::{
    convert::Infallible,
    sync::{Arc, mpsc},
    thread,
    time::Duration,
};

use incular_assets::{AssetBundle, AssetError, CachingAssetBundle};

struct Echo;

impl AssetBundle for Echo {
    fn load(&self, key: &str) -> Result<Arc<[u8]>, AssetError> {
        Ok(Arc::from(key.as_bytes()))
    }
}

/// Thread B parses `second` by reading `first`, which thread A is still
/// parsing. A then finishes `first` and immediately reads `second`, waiting
/// on B. B was notified but may not have woken: its finished wait must not
/// look like A waiting on itself.
#[test]
fn a_notified_waiter_cannot_turn_the_next_wait_into_a_false_cycle() {
    for _ in 0..32 {
        let root = Arc::new(CachingAssetBundle::new(Echo));
        let (b_waiting, about_to_wait) = mpsc::sync_channel(1);
        let (a_parsing, first_in_flight) = mpsc::sync_channel(1);
        let b = thread::spawn({
            let root = root.clone();
            move || {
                first_in_flight
                    .recv_timeout(Duration::from_secs(3))
                    .unwrap();
                root.load_structured_data("second", |text| {
                    b_waiting.send(()).unwrap();
                    let first = root
                        .load_structured_data("first", |text| Ok::<_, Infallible>(text.to_owned()))
                        .unwrap();
                    Ok::<_, Infallible>(format!("{first}+{text}"))
                })
            }
        });
        let first = root.load_structured_data("first", |text| {
            a_parsing.send(()).unwrap();
            about_to_wait.recv_timeout(Duration::from_secs(3)).unwrap();
            // Let B block on this pending parse before it completes.
            thread::sleep(Duration::from_millis(2));
            Ok::<_, Infallible>(text.to_owned())
        });
        assert_eq!(first.as_deref(), Ok("first"));
        let second = root.load_structured_data("second", |_| -> Result<String, Infallible> {
            unreachable!("B owns the second parse")
        });
        assert_eq!(second.as_deref(), Ok("first+second"));
        assert_eq!(b.join().unwrap().as_deref(), Ok("first+second"));
    }
}
