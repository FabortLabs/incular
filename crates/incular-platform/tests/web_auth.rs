use incular_platform::{
    device::DeviceError,
    links::Url,
    web_auth::{self, Outcome, Request},
};
use std::{
    future::Future,
    pin::Pin,
    sync::mpsc,
    task::{Context, Poll, Waker},
    time::{Duration, Instant},
};

fn poll<F: Future + Unpin>(future: &mut F) -> Poll<F::Output> {
    Pin::new(future).poll(&mut Context::from_waker(Waker::noop()))
}
fn wait<F: Future + Unpin>(mut future: F) -> F::Output {
    let end = Instant::now() + Duration::from_secs(4);
    loop {
        if let Poll::Ready(value) = poll(&mut future) {
            return value;
        }
        assert!(Instant::now() < end, "authorization did not finish");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn validates_endpoint_exactly_and_never_prints_credentials() {
    let request = Request::new(
        "https://issuer.example/auth?state=secret&redirect_uri=app%3A%2F%2Flogin%2Fcallback",
        "app://login/callback",
    )
    .unwrap();
    let valid = "app://login/callback?code=opaque&state=secret";
    assert!(request.accepts(valid).is_some());
    let host_only = Request::new("https://issuer.example/?state=secret", "app://callback").unwrap();
    assert!(host_only.accepts("app://callback?state=secret").is_some());
    assert!(host_only.accepts("app://callback/?state=secret").is_none());
    let https = Request::new("https://issuer.example/?state=secret&redirect_uri=https%3A%2F%2Fexample.com%3A443%2Fcallback", "https://example.com:443/callback").unwrap();
    assert!(
        https
            .accepts("https://example.com:443/callback?state=secret")
            .is_some()
    );
    assert!(
        https
            .accepts("https://example.com:444/callback?state=secret")
            .is_none()
    );

    for not in [
        "other://login/callback?state=secret",
        "app://different/callback?state=secret",
        "app://login:42/callback?state=secret",
        "app://login/callback/?state=secret",
        "app://login/other/../callback?state=secret",
        "app://login/%2e/callback?state=secret",
        "app://user@login/callback?state=secret",
        "app://login/callback?state=bad",
        "app://login/callback?state=secret&state=secret",
        "app://login/callback?state=secret#token",
    ] {
        assert!(request.accepts(not).is_none());
    }
    assert!(!format!("{request:?}").contains("secret"));
    assert!(!format!("{:?}", Outcome::Redirect(Url::parse(valid).unwrap())).contains("opaque"));
    for url in [
        "http://evil.example/?state=secret",
        "javascript:alert(1)",
        "https://user:secret@issuer.example/?state=a",
        "https://issuer.example/?state=a&state=b",
        "https://issuer.example/?state=%FF",
        "https://issuer.example/?state=%00",
        "https://issuer.example/?state=a&redirect_uri=https://evil.example/",
    ] {
        assert!(Request::new(url, "app://login/callback").is_err());
    }
    assert!(
        Request::new(
            &format!("https://issuer.example/?state={}", "a".repeat(1025)),
            "app:/callback"
        )
        .is_err()
    );
}

#[test]
fn exclusive_sessions_cancellation_and_late_result() {
    let (tx, rx) = mpsc::channel();
    let _fake = web_auth::fake(move |session| tx.send(session).unwrap());
    let mut first = web_auth::open("https://issuer.example/?state=first", "app:/callback");
    let old = rx.recv().unwrap();
    assert_eq!(
        wait(web_auth::open(
            "https://issuer.example/?state=second",
            "app:/callback"
        )),
        Err(DeviceError::Busy)
    );
    first.cancel();
    assert_eq!(poll(&mut first), Poll::Ready(Ok(Outcome::Cancelled)));
    let second = web_auth::open("https://issuer.example/?state=second", "app:/callback");
    let new = rx.recv().unwrap();
    assert!(!old.redirect("app:/callback?state=first"));
    assert!(!new.redirect("app:/callback?state=first"));
    assert!(!new.finish(Ok(Outcome::Redirect(
        Url::parse("app:/callback?state=wrong").unwrap()
    ))));
    assert!(new.redirect("app:/callback?state=second&code=code"));
    assert!(!new.redirect("app:/callback?state=second"));
    assert!(matches!(wait(second), Ok(Outcome::Redirect(_))));
    let dropped = web_auth::open("https://issuer.example/?state=third", "app:/callback");
    let session = rx.recv().unwrap();
    drop(dropped);
    assert!(session.is_finished());
}

#[test]
fn restarted_transaction_is_exact_and_one_shot() {
    assert!(!web_auth::receive_resumed(
        "app:/callback",
        "state1",
        "app:/callback?state=wrong"
    ));
    assert!(web_auth::receive_resumed(
        "app:/callback",
        "state1",
        "app:/callback?state=state1&code=opaque"
    ));
    assert!(web_auth::take_resumed("app:/other", "state1").is_none());
    assert!(web_auth::take_resumed("app:/callback", "wrong").is_none());
    assert!(web_auth::take_resumed("app:/callback", "state1").is_some());
    assert!(web_auth::take_resumed("app:/callback", "state1").is_none());
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
#[test]
fn loopback_actual_http_rejects_wrong_host_path_state_and_releases_listener() {
    use std::{
        io::{Read, Write},
        net::{TcpListener, TcpStream},
    };
    let port = TcpListener::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let host = format!("127.0.0.1:{port}");
    let redirect = format!("http://{host}/callback");
    let _auth = web_auth::fake(|session| {
        if let Err(error) = web_auth::loopback::listen(session.clone()) {
            session.finish(Err(error));
        }
    });
    let mut future = web_auth::open("https://issuer.example/?state=fresh", &redirect);
    let send = |target: &str, header: &str| {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        write!(stream, "GET {target} HTTP/1.1\r\nHost: {header}\r\n\r\n").unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        response
    };
    for (target, header) in [
        ("/callback?state=fresh", "evil.example"),
        ("/other?state=fresh", host.as_str()),
        ("/callback?state=wrong", host.as_str()),
        ("/junk/../callback?state=fresh", host.as_str()),
    ] {
        assert!(send(target, header).starts_with("HTTP/1.1 400"));
        assert!(poll(&mut future).is_pending());
    }
    let response = send("/callback?state=fresh&code=private", &host);
    assert!(response.starts_with("HTTP/1.1 200"));
    assert!(!response.contains("private"));
    assert!(matches!(wait(future), Ok(Outcome::Redirect(_))));
    #[cfg(target_os = "linux")]
    {
        // A successful server-close leaves accepted sockets in TIME_WAIT.
        // Retry immediately on the same address without picking a new port.
        let mut second = web_auth::open("https://issuer.example/?state=next", &redirect);
        assert!(send("/callback?state=fresh", &host).starts_with("HTTP/1.1 400"));
        assert!(poll(&mut second).is_pending());
        assert!(send("/callback?state=next&code=second", &host).starts_with("HTTP/1.1 200"));
        assert!(matches!(wait(second), Ok(Outcome::Redirect(_))));
    }
    let end = Instant::now() + Duration::from_secs(2);
    while TcpStream::connect(("127.0.0.1", port)).is_ok() {
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
#[test]
fn loopback_cancel_closes_listener_and_rejects_external_binding() {
    use std::net::{TcpListener, TcpStream};
    let port = TcpListener::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let _auth = web_auth::fake(|session| {
        if let Err(error) = web_auth::loopback::listen(session.clone()) {
            session.finish(Err(error));
        }
    });
    let attempt = web_auth::open(
        "https://issuer.example/?state=fresh",
        format!("http://127.0.0.1:{port}/callback"),
    );
    assert!(TcpStream::connect(("127.0.0.1", port)).is_ok());
    attempt.cancel();
    assert_eq!(wait(attempt), Ok(Outcome::Cancelled));
    #[cfg(target_os = "linux")]
    {
        let mut retry = web_auth::open(
            "https://issuer.example/?state=retry",
            format!("http://127.0.0.1:{port}/callback"),
        );
        match poll(&mut retry) {
            Poll::Ready(Err(DeviceError::Busy)) => {}
            Poll::Pending => {
                retry.cancel();
                assert_eq!(wait(retry), Ok(Outcome::Cancelled));
            }
            other => {
                panic!(
                    "a cancelled listener is Busy during cleanup, not a binding error: {other:?}"
                )
            }
        }
    }
    let end = Instant::now() + Duration::from_secs(2);
    while TcpStream::connect(("127.0.0.1", port)).is_ok() {
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(
        wait(web_auth::open(
            "https://issuer.example/?state=fresh",
            format!("http://localhost:{port}/callback")
        )),
        Err(DeviceError::Unsupported)
    );
}

#[test]
fn explicit_unsupported_host() {
    let _fake = web_auth::fake(|session| {
        session.finish(Err(DeviceError::Unsupported));
    });
    assert_eq!(
        wait(web_auth::open(
            "https://issuer.example/?state=fresh",
            "app:/callback"
        )),
        Err(DeviceError::Unsupported)
    );
}
