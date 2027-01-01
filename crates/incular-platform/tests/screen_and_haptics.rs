//! The screen stays on until the last holder lets go, and effects reach the
//! host with its answer.

use incular_platform::{
    CapabilitySupport,
    device::DeviceError,
    haptics::{self, Haptic, HapticRequest},
    screen::{self, KeepOn, ScreenRequest},
};
use std::{
    future::Future,
    pin::pin,
    sync::{Arc, Mutex, mpsc},
    task::{Context, Poll, Waker},
    thread,
};

fn now<T>(future: impl Future<Output = T>) -> T {
    match pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(answer) => answer,
        Poll::Pending => panic!("the host answered already"),
    }
}

/// The host belongs to the whole process, and a fake would answer for it. So
/// these run one after the other.
#[test]
fn the_screen_stays_on_until_the_last_holder_lets_go() {
    the_host_hears_of_the_first_and_the_last();
    a_fake_sees_the_screen_held_and_released();
}

fn the_host_hears_of_the_first_and_the_last() {
    let (sender, calls) = mpsc::channel();
    assert_eq!(
        screen::capabilities().keep_on,
        CapabilitySupport::Unknown,
        "before the application runs"
    );
    let dropped_early = screen::keep_on();
    drop(dropped_early);
    let mut early = screen::keep_on();

    let off = sender.clone();
    let refuses = Arc::new(Mutex::new(false));
    let refuse = refuses.clone();
    screen::install_host(
        screen::Capabilities::new(CapabilitySupport::Supported),
        move |reply| {
            sender.send("on").expect("the test listens");
            reply.send(if *refuse.lock().expect("the flag") {
                Err(DeviceError::Unavailable)
            } else {
                Ok(())
            });
        },
        move || off.send("off").expect("the test listens"),
    );
    let calls = || calls.try_iter().collect::<Vec<_>>();
    assert_eq!(calls(), ["on", "off", "on"], "what waited, in its order");
    assert_eq!(now(early.started()), Ok(()));
    assert_eq!(now(early.started()), Ok(()), "the answer stays");
    assert!(screen::capabilities().keep_on.is_supported());

    let second = screen::keep_on();
    drop(early);
    assert_eq!(calls(), ["on"], "the second still holds it");
    thread::spawn(move || drop(second))
        .join()
        .expect("another thread may let go");
    assert_eq!(calls(), ["off"]);

    *refuses.lock().expect("the flag") = true;
    let mut refused = screen::keep_on();
    assert_eq!(now(refused.started()), Err(DeviceError::Unavailable));
    drop(refused);
    assert_eq!(calls(), ["on", "off"]);
}

#[test]
fn a_holder_can_live_in_the_state_of_any_thread() {
    fn is_send_and_sync<T: Send + Sync>() {}
    is_send_and_sync::<KeepOn>();
}

fn a_fake_sees_the_screen_held_and_released() {
    let (sender, requests) = mpsc::channel();
    let _screen = screen::fake(move |request| {
        let name = match request {
            ScreenRequest::KeepOn { reply } => {
                reply.send(Err(DeviceError::Unsupported));
                "on"
            }
            ScreenRequest::LetGo => "off",
            ScreenRequest::Capabilities { .. } => "capabilities",
        };
        sender.send(name).expect("the test listens");
    });
    let mut screen = screen::keep_on();
    assert_eq!(now(screen.started()), Err(DeviceError::Unsupported));
    drop(screen);
    assert_eq!(requests.try_iter().collect::<Vec<_>>(), ["on", "off"]);
}

#[test]
fn effects_reach_the_host() {
    let (sender, played) = mpsc::channel();
    let _haptics = haptics::fake(move |request| match request {
        HapticRequest::Capabilities { reply } => {
            reply.send(Ok(haptics::Capabilities::new(CapabilitySupport::Supported)));
        }
        HapticRequest::Play { haptic, reply } => {
            sender.send(haptic).expect("the test listens");
            reply.send(if haptic == Haptic::Vibrate {
                Err(DeviceError::Unavailable)
            } else {
                Ok(())
            });
        }
    });
    assert!(haptics::capabilities().play.is_supported());
    assert_eq!(now(haptics::play(Haptic::SuccessNotification)), Ok(()));
    assert_eq!(
        now(haptics::play(Haptic::Vibrate)),
        Err(DeviceError::Unavailable)
    );
    // Nobody waits for this one.
    drop(haptics::play(Haptic::SelectionClick));
    assert_eq!(
        played.try_iter().collect::<Vec<_>>(),
        [
            Haptic::SuccessNotification,
            Haptic::Vibrate,
            Haptic::SelectionClick
        ]
    );
}
