//! Browser and native target-platform detection.

use incular_config::TargetPlatform;

#[test]
fn browser_platform_prefers_ios_and_android_before_desktop_fallbacks() {
    for (property, agent, touches, expected) in [
        ("MacIntel", "Desktop Chrome", 0, TargetPlatform::MacOs),
        ("MacIntel", "Desktop Safari", 2, TargetPlatform::MacOs),
        ("MacIntel", "Desktop Safari", 3, TargetPlatform::Ios),
        ("IPHONE", "Mobile Safari", 1, TargetPlatform::Ios),
        ("iPad", "", 0, TargetPlatform::Ios),
        ("iPod", "", 0, TargetPlatform::Ios),
        (
            "Linux armv8l",
            "Mozilla Android 16",
            5,
            TargetPlatform::Android,
        ),
        ("Linux x86_64", "Desktop Chrome", 4, TargetPlatform::Linux),
        ("Win32", "Desktop Edge", 8, TargetPlatform::Windows),
        ("Unrecognized", "No hints", 0, TargetPlatform::Android),
        ("", "", 0, TargetPlatform::Android),
    ] {
        assert_eq!(
            TargetPlatform::from_browser(property, agent, touches),
            expected,
            "{property}"
        );
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn native_adaptive_default_remains_the_compile_time_platform() {
    assert_eq!(TargetPlatform::current(), TargetPlatform::host());
    assert_eq!(TargetPlatform::default(), TargetPlatform::host());
}
