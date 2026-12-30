//! Links go out to the host and come in to whoever listens; what could run
//! instead of open does neither.

use incular_platform::{
    CapabilitySupport,
    device::{DeviceError, DeviceFuture},
    links::{self, Capabilities, DeclaredLinks, LinkRequest, Url, is_link},
};
use std::{
    ffi::OsString,
    future::Future,
    pin::pin,
    sync::mpsc,
    task::{Context, Poll, Waker},
};

fn poll<T>(future: impl Future<Output = T>) -> Poll<T> {
    pin!(future).poll(&mut Context::from_waker(Waker::noop()))
}

fn answer(future: DeviceFuture<()>) -> Result<(), DeviceError> {
    match poll(future) {
        Poll::Ready(answer) => answer,
        Poll::Pending => panic!("the host answered already"),
    }
}

fn url(address: &str) -> Url {
    Url::parse(address).expect("an address")
}

#[test]
fn only_addresses_reach_the_host() {
    let (sender, opened) = mpsc::channel();
    let _links = links::fake(move |request| {
        if let LinkRequest::Open { url, reply } = request {
            sender.send(url.to_string()).expect("the test listens");
            reply.send(Ok(()));
        }
    });

    assert_eq!(answer(links::open("https://example.com/a?b=c")), Ok(()));
    assert_eq!(answer(links::open(url("mailto:me@example.com"))), Ok(()));
    assert_eq!(
        opened.try_iter().collect::<Vec<_>>(),
        ["https://example.com/a?b=c", "mailto:me@example.com"]
    );

    for dangerous in [
        "file:///etc/passwd",
        r"C:\Windows\System32\calc.exe",
        "javascript:alert(1)",
        "JavaScript:alert(1)",
        "data:text/html,<script>",
        "shell:startup",
        "content://media/1",
    ] {
        assert_eq!(
            answer(links::open(dangerous)),
            Err(DeviceError::Unsupported),
            "{dangerous}"
        );
    }
    let Err(DeviceError::Platform { message, .. }) = answer(links::open("example.com")) else {
        panic!("an address needs its scheme");
    };
    assert!(message.contains("\"example.com\""), "{message}");
    assert_eq!(opened.try_iter().count(), 0);
}

/// One test, because the host and its listeners belong to the whole process.
#[test]
fn links_wait_for_the_first_listener() {
    let next =
        |links: &mut incular_platform::device::DeviceEvents<Url>| match poll(links.try_next()) {
            Poll::Ready(link) => link.unwrap().map(|link| link.to_string()),
            Poll::Pending => None,
        };
    links::deliver(&url("notes://launch"));
    links::deliver(&url("file:///tmp/a.txt"));
    let mut early = links::incoming();
    assert_eq!(next(&mut early), None, "the application does not run yet");

    let supported = CapabilitySupport::Supported;
    links::install_host(Capabilities::new(supported, supported), |_, reply| {
        reply.send(Err(DeviceError::Unavailable));
    });
    assert_eq!(links::capabilities().incoming, supported);
    assert_eq!(
        answer(links::open("https://example.com")),
        Err(DeviceError::Unavailable)
    );
    assert_eq!(next(&mut early).as_deref(), Some("notes://launch"));
    assert_eq!(next(&mut early), None, "files are not links");

    let mut late = links::incoming();
    assert_eq!(next(&mut late), None, "the first listener had that link");
    links::deliver(&url("notes://second"));
    assert_eq!(next(&mut early).as_deref(), Some("notes://second"));
    assert_eq!(next(&mut late).as_deref(), Some("notes://second"));

    // A page that listens closes and opens again.
    drop((early, late));
    links::deliver(&url("notes://between"));
    assert_eq!(
        next(&mut links::incoming()).as_deref(),
        Some("notes://between")
    );
}

#[test]
fn a_declared_link_is_the_only_argument() {
    let declared = DeclaredLinks::parse("com.example.notes notes notes-beta").unwrap();
    assert_eq!(declared.app_id(), "com.example.notes");
    assert_eq!(declared.schemes(), ["notes", "notes-beta"]);
    assert_eq!(DeclaredLinks::parse("com.example.notes"), None);
    assert_eq!(DeclaredLinks::parse(""), None);

    let launch = |arguments: &[&str]| {
        let arguments: Vec<_> = arguments.iter().map(OsString::from).collect();
        declared.launch_link(&arguments).map(|url| url.to_string())
    };
    assert_eq!(launch(&["notes://today"]).as_deref(), Some("notes://today"));
    assert_eq!(launch(&["NOTES-beta:x"]).as_deref(), Some("notes-beta:x"));
    assert_eq!(launch(&["https://example.com"]), None);
    assert_eq!(launch(&["today"]), None);
    assert_eq!(launch(&["notes://a", "--delete-all"]), None);
    assert_eq!(launch(&[]), None);
}

#[test]
fn windows_paths_are_not_links() {
    assert!(!is_link(&url(r"C:\app.exe")));
    assert!(is_link(&url("tel:+123")));
}
