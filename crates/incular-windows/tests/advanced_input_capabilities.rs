#[cfg(target_os = "windows")]
#[test]
fn windows_facade_supports_pen_and_confirmed_native_trackpad_gestures() {
    use incular_platform::{CapabilitySupport, NativeWindowSystem};

    let capabilities = incular_windows::advanced_input_capabilities(NativeWindowSystem::Win32);
    assert_eq!(capabilities.stylus, CapabilitySupport::Supported);
    assert_eq!(capabilities.trackpad_gestures, CapabilitySupport::Supported);

    let other = incular_windows::advanced_input_capabilities(NativeWindowSystem::Other);
    assert_eq!(other.stylus, CapabilitySupport::Unsupported);
    assert_eq!(other.trackpad_gestures, CapabilitySupport::Unsupported);
}
