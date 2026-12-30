//! Results of other activities reach the caller that opened them.

use incular_android::activity_requests::ActivityRequests;
use incular_platform::device::{DeviceError, DeviceFuture};
use std::{
    collections::HashSet,
    future::Future,
    pin::pin,
    task::{Context, Poll, Waker},
};

fn poll<T>(future: &mut DeviceFuture<T>) -> Poll<Result<T, DeviceError>> {
    pin!(future).poll(&mut Context::from_waker(Waker::noop()))
}

#[test]
fn each_caller_gets_its_own_result_once() {
    let mut requests = ActivityRequests::default();
    let (reply, mut first) = DeviceFuture::channel();
    let first_code = requests.add(reply);
    let (reply, mut second) = DeviceFuture::channel();
    let second_code = requests.add(reply);
    requests.take(second_code).unwrap().send(Ok("second"));
    assert_eq!(poll(&mut second), Poll::Ready(Ok("second")));
    assert_eq!(poll(&mut first), Poll::Pending);
    assert!(requests.take(second_code).is_none());
    // Closed for good.
    drop(requests.take(first_code));
    assert_eq!(poll(&mut first), Poll::Ready(Err(DeviceError::Stopped)));
}

#[test]
fn codes_stay_in_their_range_and_skip_open_requests() {
    let mut requests = ActivityRequests::<()>::default();
    let open = requests.add(DeviceFuture::channel().0);
    let mut seen = HashSet::new();
    // More than there are codes.
    for _ in 0..0x1800 {
        let code = requests.add(DeviceFuture::channel().0);
        assert_ne!(code, open);
        // What `ActivityResults.kt` takes, and Android allows 16 bits.
        assert!((0x2000..0x3000).contains(&code));
        seen.insert(code);
        assert!(requests.take(code).is_some());
    }
    assert_eq!(seen.len(), 0xfff);
}
