//! What an app sees of its secrets, with memory or a fake in place of the
//! system.

use incular_platform::device::DeviceError;
use incular_secrets::{self as secrets, SecretRequest, Secrets};
use std::{
    future::Future,
    pin::pin,
    sync::mpsc,
    task::{Context, Poll, Waker},
};

/// The answer of a store that answers at once.
fn now<T>(future: impl Future<Output = T>) -> T {
    match pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("the store has not answered"),
    }
}

fn is_misuse<T>(answer: Result<T, DeviceError>) -> bool {
    matches!(answer, Err(DeviceError::Platform { code: 0, .. }))
}

#[test]
fn a_secret_is_there_until_it_is_removed() {
    let _memory = secrets::fake_in_memory();
    let app = Secrets::open("com.example.app");
    assert_eq!(now(app.get("token")), Ok(None));
    now(app.set("token", "abc")).unwrap();
    now(app.set("token", "déf")).unwrap();
    // Another handle to the same store.
    let again = Secrets::open("com.example.app");
    assert_eq!(now(again.get("token")), Ok(Some("déf".into())));
    now(again.remove("token")).unwrap();
    now(again.remove("token")).unwrap();
    assert_eq!(now(app.get("token")), Ok(None));
}

#[test]
fn stores_do_not_share_secrets() {
    let _memory = secrets::fake_in_memory();
    let ada = Secrets::open_named("com.example.app", "ada");
    let bob = Secrets::open_named("com.example.app", "bob");
    for store in [&ada, &bob, &Secrets::open("com.example.other")] {
        now(store.set("token", store.name())).unwrap();
    }
    now(ada.set("refresh", "x")).unwrap();
    now(ada.clear()).unwrap();
    assert_eq!(now(ada.get("token")), Ok(None));
    assert_eq!(now(ada.get("refresh")), Ok(None));
    assert_eq!(now(bob.get("token")), Ok(Some("bob".into())));
}

#[test]
fn bytes_that_are_not_text_need_get_bytes() {
    let _memory = secrets::fake_in_memory();
    let app = Secrets::open("com.example.app");
    now(app.set("key", [0, 255])).unwrap();
    assert_eq!(now(app.get_bytes("key")), Ok(Some(vec![0, 255])));
    assert!(is_misuse(now(app.get("key"))));
}

#[test]
fn a_bad_name_never_reaches_the_system() {
    let _system = secrets::fake(|request| panic!("{request:?}"));
    let long = "x".repeat(101);
    for name in ["", ".", "..", "a/b", "a\\b", "a:", ".a", "a.", "é", &long] {
        assert!(is_misuse(now(Secrets::open(name).clear())), "{name:?}");
        let store = Secrets::open_named("com.example.app", name);
        assert!(is_misuse(now(store.get("token"))), "{name:?}");
        assert!(is_misuse(now(store.remove("token"))), "{name:?}");
    }
    let app = Secrets::open("com.example.app");
    for key in ["", &long] {
        assert!(is_misuse(now(app.set(key, "x"))), "{key:?}");
        assert!(is_misuse(now(app.get_bytes(key))), "{key:?}");
    }
}

#[test]
fn requests_start_with_the_call_and_print_no_secret() {
    let (sender, requests) = mpsc::channel();
    let _system = secrets::fake(move |request| sender.send(request).expect("the test listens"));
    let app = Secrets::open("com.example.app");
    drop(app.set("any key: ü/", "hunter2"));
    let request = requests.try_recv().expect("sent unpolled");
    let text = format!("{request:?}");
    assert!(
        text.contains("any key") && !text.contains("hunter2"),
        "{text}"
    );
    assert!(matches!(request, SecretRequest::Set { value, .. } if value == b"hunter2"));

    let answer = app.get("token");
    requests.recv().unwrap().fail(DeviceError::Unavailable);
    assert_eq!(now(answer), Err(DeviceError::Unavailable));
    let answer = app.get("token");
    drop(requests.recv());
    assert_eq!(now(answer), Err(DeviceError::Stopped));
}
