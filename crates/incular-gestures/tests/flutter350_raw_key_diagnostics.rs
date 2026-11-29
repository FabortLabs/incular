//! Legacy raw packet diagnostics and Linux value-mask checks.
use incular_core::KeyState;
use incular_gestures::{
    AppleKeyPlatform, AppleRawKeyData, LinuxKeyToolkit, LinuxRawKeyData, RawKeyPlatformData,
};

fn apple(platform: AppleKeyPlatform, code: u32) -> String {
    let event = AppleRawKeyData {
        platform,
        key_code: code,
        characters: Some("A".into()),
        characters_ignoring_modifiers: "a".into(),
        modifiers: 0x10,
    }
    .into_event(KeyState::Down, false);
    let Some(RawKeyPlatformData::Apple(data)) = event.data() else {
        panic!("Apple metadata was not retained");
    };
    data.to_string()
}

#[test]
fn macos_raw_key_diagnostics_report_the_original_platform_fields() {
    assert_eq!(
        apple(AppleKeyPlatform::MAC_OS, 0x60),
        "RawKeyEventDataMacOs(characters: A, charactersIgnoringModifiers: a, keyCode: 96, modifiers: 16)"
    );
}

#[test]
fn ios_raw_key_diagnostics_report_the_original_platform_fields() {
    assert_eq!(
        apple(AppleKeyPlatform::Ios, 0x04),
        "RawKeyEventDataIos(characters: A, charactersIgnoringModifiers: a, keyCode: 4, modifiers: 16)"
    );
}

fn linux(toolkit: LinuxKeyToolkit, value: u64) -> String {
    let event = LinuxRawKeyData {
        toolkit,
        is_down: true,
        scan_code: 0x26,
        key_code: 65,
        modifiers: 0x10,
        ..Default::default()
    }
    .try_with_unicode_scalar_values(value)
    .unwrap()
    .into_event(false);
    let Some(RawKeyPlatformData::Linux(data)) = event.data() else {
        panic!("Linux metadata was not retained");
    };
    data.to_string()
}

#[test]
fn glfw_raw_key_diagnostics_keep_toolkit_and_supplementary_value() {
    assert_eq!(
        linux(LinuxKeyToolkit::Glfw, 0x10ffff),
        "RawKeyEventDataLinux(toolkit: GLFW, unicodeScalarValues: 1114111, scanCode: 38, keyCode: 65, modifiers: 16, isDown: true)"
    );
}

#[test]
fn gtk_raw_key_diagnostics_keep_toolkit_and_numeric_metadata() {
    assert_eq!(
        linux(LinuxKeyToolkit::Gtk, 113),
        "RawKeyEventDataLinux(toolkit: GTK, unicodeScalarValues: 113, scanCode: 38, keyCode: 65, modifiers: 16, isDown: true)"
    );
}

fn rejects_wide_packet(toolkit: LinuxKeyToolkit) {
    let raw = LinuxRawKeyData {
        toolkit,
        scan_code: 0x26,
        key_code: 65,
        is_down: true,
        ..Default::default()
    };
    assert!(raw.try_with_unicode_scalar_values(0x1F00000000).is_err());
    assert!(raw.try_with_unicode_scalar_values(1_u64 << 32).is_err());
    assert_eq!(
        raw.try_with_unicode_scalar_values(u64::from(u32::MAX))
            .unwrap()
            .unicode_scalar_values,
        u32::MAX
    );
    assert_eq!(
        raw.try_with_unicode_scalar_values(0x10ffff)
            .unwrap()
            .key_label(),
        Some('\u{10ffff}')
    );
}

#[test]
fn glfw_refuses_a_unicode_field_above_the_value_mask_before_mapping_the_key() {
    rejects_wide_packet(LinuxKeyToolkit::Glfw);
}

#[test]
fn gtk_refuses_a_unicode_field_above_the_value_mask_before_mapping_the_key() {
    rejects_wide_packet(LinuxKeyToolkit::Gtk);
}

#[test]
fn an_optional_logical_override_is_only_printed_when_present() {
    assert!(
        apple(
            AppleKeyPlatform::MacOs {
                specified_logical_key: Some(97)
            },
            0x60
        )
        .ends_with(", specifiedLogicalKey: 97)")
    );
    let data = LinuxRawKeyData {
        specified_logical_key: Some(118),
        ..Default::default()
    };
    assert!(data.to_string().ends_with(", specifiedLogicalKey: 118)"));
}
