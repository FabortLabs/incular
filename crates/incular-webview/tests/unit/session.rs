use super::*;
use crate::{NavigationPolicy, Origin};
use incular_platform::device::DeviceFuture;
use std::{
    future::Future,
    pin::Pin,
    task::{Context, Poll, Waker},
};

fn poll<T>(future: &mut DeviceFuture<T>) -> Poll<Result<T, DeviceError>> {
    Pin::new(future).poll(&mut Context::from_waker(Waker::noop()))
}
fn caps() -> Capabilities {
    Capabilities {
        load: true,
        ..Default::default()
    }
}
#[test]
fn before_mount_and_after_dispose_are_not_success() {
    let s = Shared::new(Options::default());
    let (r, mut f) = DeviceFuture::channel();
    assert_eq!(s.request(&Command::Reload, Reply::Unit(r)), None);
    assert_eq!(poll(&mut f), Poll::Ready(Err(DeviceError::Unavailable)));
    let g = s.begin(caps()).unwrap();
    assert!(s.begin(caps()).is_none());
    let (r, mut f) = DeviceFuture::channel();
    assert_eq!(s.request(&Command::Reload, Reply::Unit(r)), None);
    assert_eq!(poll(&mut f), Poll::Ready(Err(DeviceError::Unsupported)));
    s.dispose();
    assert!(!s.current(g));
    assert!(lookup(s.token).is_none());
    assert!(s.begin(caps()).is_none());
}
#[test]
fn stale_callbacks_never_complete_replacement_request() {
    let s = Shared::new(Options::default());
    let g = s.begin(caps()).unwrap();
    let (r, mut f) = DeviceFuture::channel();
    let (_, id) = s
        .request(&Command::LoadHtml("x".into()), Reply::Unit(r))
        .unwrap();
    s.close(g);
    assert_eq!(poll(&mut f), Poll::Ready(Err(DeviceError::Stopped)));
    let next = s.begin(caps()).unwrap();
    let (r, mut f) = DeviceFuture::channel();
    let (_, next_id) = s
        .request(&Command::LoadHtml("y".into()), Reply::Unit(r))
        .unwrap();
    assert_ne!(next, g);
    assert_ne!(next_id, id);
    s.complete(g, next_id, Ok(Value::Null));
    assert_eq!(poll(&mut f), Poll::Pending);
    s.close(g);
    s.complete(next, next_id, Ok(Value::Null));
    assert_eq!(poll(&mut f), Poll::Ready(Ok(())));
}
#[test]
fn bounded_queue_and_authorized_frame() {
    let allowed = Origin::parse("https://example.test:443").unwrap();
    let s = Shared::new(Options {
        javascript: true,
        message_origins: vec![allowed.clone()],
        navigation: NavigationPolicy::Origins(vec![allowed]),
        ..Default::default()
    });
    let g = s.begin(caps()).unwrap();
    let mut futures = Vec::new();
    for _ in 0..MAX_PENDING {
        let (r, f) = DeviceFuture::channel();
        assert!(
            s.request(&Command::LoadHtml("".into()), Reply::Unit(r))
                .is_some()
        );
        futures.push(f);
    }
    let (r, mut f) = DeviceFuture::channel();
    assert!(
        s.request(&Command::LoadHtml("".into()), Reply::Unit(r))
            .is_none()
    );
    assert_eq!(poll(&mut f), Poll::Ready(Err(DeviceError::Busy)));
    s.ready(g);
    s.navigation(g, true, "https://example.test/".into());
    let mut events = s.events();
    s.message(g, "https://example.test", false, "subframe".into());
    s.message(g, "https://evil.test", true, "wrong origin".into());
    s.message(
        g,
        "https://example.test",
        true,
        "x".repeat(policy::MAX_BODY + 1),
    );
    s.message(g, "https://example.test", true, "valid".into());
    let mut next = std::pin::pin!(events.try_next());
    assert!(
        matches!(next.as_mut().poll(&mut Context::from_waker(Waker::noop())),Poll::Ready(Ok(Some(Event::Message{body,..}))) if body=="valid")
    );
    s.close(g);
    for mut f in futures {
        assert_eq!(poll(&mut f), Poll::Ready(Err(DeviceError::Stopped)));
    }
}

#[test]
fn cookie_selection_is_host_path_and_secure_scoped() {
    let url = policy::http_url("https://sub.example.test/accounts/one").unwrap();
    assert!(policy::cookie_matches(
        &url,
        ".example.test",
        "/accounts",
        true
    ));
    assert!(policy::cookie_matches(
        &url,
        "sub.example.test",
        "/accounts",
        false
    ));
    assert!(!policy::cookie_matches(&url, "example.test", "/", false));
    assert!(!policy::cookie_matches(&url, ".ample.test", "/", false));
    assert!(!policy::cookie_matches(
        &url,
        "sub.example.test",
        "/account",
        false
    ));
    let plain = policy::http_url("http://sub.example.test/accounts").unwrap();
    assert!(!policy::cookie_matches(
        &plain,
        "sub.example.test",
        "/",
        true
    ));
}

#[test]
fn file_chooser_reply_is_bound_to_generation_and_local_uri() {
    let s = Shared::new(Options::default());
    let c = Capabilities {
        load: true,
        file_chooser: true,
        ..Default::default()
    };
    let old = s.begin(c).unwrap();
    s.close(old);
    let now = s.begin(c).unwrap();
    let (r, mut f) = DeviceFuture::channel();
    let stale = Command::FileChooser {
        request: FileChooserId {
            generation: old,
            serial: 1,
        },
        uris: None,
    };
    assert!(s.request(&stale, Reply::Unit(r)).is_none());
    assert_eq!(poll(&mut f), Poll::Ready(Err(DeviceError::Unavailable)));
    for uri in [
        "https://example.test/file",
        "file://other-host/path",
        "file:///path?credential=x",
        "content://user:pass@provider/item",
    ] {
        let command = Command::FileChooser {
            request: FileChooserId {
                generation: now,
                serial: 1,
            },
            uris: Some(vec![uri.into()]),
        };
        assert!(command.validate(&s.options).is_err());
    }
    for uri in ["file:///local/selected.txt", "content://provider/selected"] {
        let command = Command::FileChooser {
            request: FileChooserId {
                generation: now,
                serial: 1,
            },
            uris: Some(vec![uri.into()]),
        };
        assert!(command.validate(&s.options).is_ok());
    }
}

#[test]
fn dispose_ends_event_stream_but_unmount_allows_remount() {
    let s = Shared::new(Options::default());
    let mut events = s.events();
    let generation = s.begin(caps()).unwrap();
    s.close(generation);
    {
        let mut next = std::pin::pin!(events.try_next());
        assert!(matches!(
            next.as_mut().poll(&mut Context::from_waker(Waker::noop())),
            Poll::Ready(Ok(Some(Event::Closed)))
        ));
    }
    let new = s.begin(caps()).unwrap();
    s.ready(new);
    {
        let mut next = std::pin::pin!(events.try_next());
        assert!(matches!(
            next.as_mut().poll(&mut Context::from_waker(Waker::noop())),
            Poll::Ready(Ok(Some(Event::Ready(_))))
        ));
    }
    s.dispose();
    {
        let mut next = std::pin::pin!(events.try_next());
        assert!(matches!(
            next.as_mut().poll(&mut Context::from_waker(Waker::noop())),
            Poll::Ready(Ok(Some(Event::Closed)))
        ));
    }
    let mut next = std::pin::pin!(events.try_next());
    assert!(matches!(
        next.as_mut().poll(&mut Context::from_waker(Waker::noop())),
        Poll::Ready(Ok(None))
    ));
}
