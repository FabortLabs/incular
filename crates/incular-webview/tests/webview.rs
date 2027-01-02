#[cfg(any(target_os = "windows", target_os = "linux"))]
use incular_webview::{DeviceError, Options, WebViewController};
use incular_webview::{NavigationPolicy, Origin};

#[test]
fn origins_are_exact_and_credentials_are_rejected() {
    let parsed = Origin::parse("https://example.test:443").unwrap();
    assert_eq!(parsed.as_str(), "https://example.test");
    let policy = NavigationPolicy::Origins(vec![parsed]);
    for url in [
        "https://example.test/hello?q=private",
        "https://example.test:443/",
    ] {
        assert!(policy.allows(url));
    }
    for url in [
        "https://example.test.evil.test/",
        "https://example.test:444/",
        "http://example.test/",
        "https://user:password@example.test/",
        "file:///tmp/test",
        "data:text/html,hello",
    ] {
        assert!(!policy.allows(url));
    }
    for origin in [
        "https://*.example.test",
        "https://example.test/a",
        "https://example.test/?q=1",
        "https://example.test/#f",
    ] {
        assert!(Origin::parse(origin).is_err());
    }
}
#[test]
#[cfg(any(target_os = "windows", target_os = "linux"))]
fn unsupported_desktop_does_not_return_a_blank_controller() {
    assert!(matches!(
        WebViewController::new(Options::default()),
        Err(DeviceError::Unsupported)
    ));
}
