//! Legacy raw packet diagnostics and Linux value-mask checks.
use incular_core::{Code, KeyState, Location};
use incular_gestures::{
    AndroidRawKeyData, AppleKeyPlatform, AppleRawKeyData, FuchsiaRawKeyData, LinuxKeyToolkit,
    LinuxRawKeyData, RawKeyPlatformData, WebRawKeyData, WindowsRawKeyData,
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

#[test]
fn android_description_uses_six_original_fields_not_device_or_repeat_metadata() {
    let event = AndroidRawKeyData {
        code_point: 65,
        plain_code_point: 97,
        key_code: 29,
        scan_code: 30,
        event_source: 0x101,
        repeat_count: 42,
        ..Default::default()
    }
    .into_event(KeyState::Down, Some("A".into()));
    assert!(
        matches!(event.data(), Some(RawKeyPlatformData::Android(data)) if data.repeat_count == 42 && data.event_source == 0x101)
    );
    assert_eq!(
        event.data().unwrap().to_string(),
        "RawKeyEventDataAndroid(flags: 0, codePoint: 65, plainCodePoint: 97, keyCode: 29, scanCode: 30, metaState: 0)"
    );
}

#[test]
fn fuchsia_description_reports_full_hid_usage_and_modifier_mask() {
    let event = FuchsiaRawKeyData {
        hid_usage: 0x70004,
        code_point: 97,
        modifiers: 0x10,
    }
    .into_event(KeyState::Down, false);
    assert_eq!(
        event.data().unwrap().to_string(),
        "RawKeyEventDataFuchsia(hidUsage: 458756, codePoint: 97, modifiers: 16)"
    );
}

#[test]
fn windows_description_retains_nonprinting_character_code_points() {
    let event = WindowsRawKeyData {
        key_code: 0x10,
        scan_code: 0x1e,
        character_code_point: 10,
        modifiers: 0x20,
    }
    .into_event(KeyState::Down, false);
    assert_eq!(
        event.data().unwrap().to_string(),
        "RawKeyEventDataWindows(keyCode: 16, scanCode: 30, characterCodePoint: 10, modifiers: 32)"
    );
}

#[test]
fn web_description_shows_raw_right_location_and_the_standard_default() {
    let data = WebRawKeyData {
        code: "KeyA".into(),
        key: "a".into(),
        meta_state: 0x10,
        key_code: 0x41,
        ..Default::default()
    };
    for (data, location, expected) in [
        (
            WebRawKeyData {
                location: 2,
                ..data.clone()
            },
            Location::Right,
            "RawKeyEventDataWeb(code: KeyA, key: a, location: 2, metaState: 16, keyCode: 65)",
        ),
        (
            data,
            Location::Standard,
            "RawKeyEventDataWeb(code: KeyA, key: a, location: 0, metaState: 16, keyCode: 65)",
        ),
    ] {
        let event = data.into_event(KeyState::Down, false, false);
        assert_eq!(event.data().unwrap().to_string(), expected);
        assert_eq!(event.physical_key(), Code::KeyA);
        assert_eq!(event.portable().location, location);
    }
}
