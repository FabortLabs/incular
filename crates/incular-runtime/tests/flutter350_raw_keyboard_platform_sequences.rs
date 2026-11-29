use std::{cell::RefCell, rc::Rc};

use incular_core::KeyState;
use incular_runtime::{KeyMessage, Runtime};
use incular_widgets::{
    AndroidRawKeyData, AppleKeyPlatform, AppleRawKeyData, FuchsiaRawKeyData, LinuxKeyToolkit,
    LinuxRawKeyData, RawKeyEvent, SizedBox, WebRawKeyData, WindowsRawKeyData,
};
use serde_json::Value;

// A fixture adapter only. Each packet is decoded by the real Incular
// platform datatype and sent through the live raw-key runtime ingress.
fn decode(packet: &Value) -> RawKeyEvent {
    let number = |key| {
        packet[key]
            .as_u64()
            .map(|n| u32::try_from(n).unwrap())
            .unwrap_or_default()
    };
    let string = |key| packet[key].as_str().unwrap_or_default().to_owned();
    let is_down = match packet["type"].as_str() {
        Some("keydown") => true,
        Some("keyup") => false,
        kind => panic!("unexpected raw event kind: {kind:?}"),
    };
    let state = if is_down {
        KeyState::Down
    } else {
        KeyState::Up
    };
    match packet["keymap"].as_str() {
        Some("linux") => LinuxRawKeyData {
            toolkit: match packet["toolkit"].as_str() {
                Some("glfw") => LinuxKeyToolkit::Glfw,
                Some("gtk") => LinuxKeyToolkit::Gtk,
                toolkit => panic!("unexpected Linux toolkit: {toolkit:?}"),
            },
            is_down,
            unicode_scalar_values: number("unicodeScalarValues"),
            scan_code: number("scanCode"),
            key_code: number("keyCode"),
            modifiers: number("modifiers"),
            specified_logical_key: packet["specifiedLogicalKey"].as_u64(),
        }
        .into_event(false),
        Some("android") => AndroidRawKeyData {
            flags: number("flags"),
            code_point: number("codePoint"),
            plain_code_point: number("plainCodePoint"),
            key_code: number("keyCode"),
            scan_code: number("scanCode"),
            meta_state: number("metaState"),
            ..AndroidRawKeyData::default()
        }
        .into_event(state, packet["character"].as_str().map(str::to_owned)),
        Some("macos" | "ios") => AppleRawKeyData {
            platform: if packet["keymap"] == "ios" {
                AppleKeyPlatform::Ios
            } else {
                AppleKeyPlatform::MacOs {
                    specified_logical_key: packet["specifiedLogicalKey"].as_u64(),
                }
            },
            key_code: number("keyCode"),
            characters: packet["characters"].as_str().map(str::to_owned),
            characters_ignoring_modifiers: string("charactersIgnoringModifiers"),
            modifiers: number("modifiers"),
        }
        .into_event(state, false),
        Some("fuchsia") => FuchsiaRawKeyData {
            hid_usage: number("hidUsage"),
            code_point: number("codePoint"),
            modifiers: number("modifiers"),
        }
        .into_event(state, false),
        Some("windows") => WindowsRawKeyData {
            key_code: number("keyCode"),
            scan_code: number("scanCode"),
            character_code_point: number("characterCodePoint"),
            modifiers: number("modifiers"),
        }
        .into_event(state, false),
        Some("web") => WebRawKeyData {
            code: string("code"),
            key: string("key"),
            location: number("location"),
            meta_state: number("metaState"),
            key_code: number("keyCode"),
        }
        .into_event(state, false, false),
        map => panic!("unexpected keymap: {map:?}"),
    }
}

#[test]
fn original_platform_sequences_deliver_characters_and_track_pressed_keys() {
    let profiles: Vec<Value> = serde_json::from_str(include_str!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/raw-keyboard-platform-sequences.json"
    )).unwrap();
    assert_eq!(profiles.len(), 25);

    let mut mismatches = Vec::new();
    for profile in profiles {
        let scenario = profile["scenario"].as_str().unwrap();
        let platform = profile["platform"].as_str().unwrap();
        let mut runtime = Runtime::new(SizedBox::shrink().into()).unwrap();
        assert!(
            runtime
                .legacy_raw_keyboard()
                .logical_keys_pressed()
                .is_empty()
        );
        let observed = Rc::new(RefCell::new(Vec::new()));
        let _listener = runtime.add_raw_keyboard_listener({
            let observed = observed.clone();
            move |event| {
                observed
                    .borrow_mut()
                    .push(event.character().map(|value| value.into_owned()));
            }
        });
        for (step, fixture) in profile["events"].as_array().unwrap().iter().enumerate() {
            observed.borrow_mut().clear();
            runtime.dispatch_key_message(KeyMessage::Raw(decode(&fixture["packet"])));
            if matches!(scenario, "printable" | "nonprintable") {
                let expected: Vec<Option<String>> =
                    serde_json::from_value(fixture["characters"].clone()).unwrap();
                let got = observed.borrow();
                if *got != expected {
                    mismatches.push(format!(
                        "{scenario}/{platform}/{step}: character callback {got:?} != {expected:?}"
                    ));
                }
            } else {
                let expected: Vec<u64> =
                    serde_json::from_value(fixture["pressed"].clone()).unwrap();
                let mut got: Vec<_> = runtime
                    .legacy_raw_keyboard()
                    .logical_keys_pressed()
                    .iter()
                    .map(|key| key.key_id())
                    .collect();
                got.sort_unstable();
                if got != expected {
                    mismatches.push(format!(
                        "{scenario}/{platform}/{step}: pressed {got:x?} != {expected:x?}"
                    ));
                }
            }
        }
    }
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
}

#[test]
fn sideless_modifier_snapshots_infer_both_sides_on_glfw_but_only_left_on_web() {
    use incular_core::LogicalKeyboardKey as L;
    use serde_json::json;

    let linux = json!({
        "type":"keydown", "keymap":"linux", "toolkit":"glfw",
        "keyCode":65, "scanCode":38, "unicodeScalarValues":97, "modifiers":15,
    });
    let web = json!({
        "type":"keydown", "keymap":"web", "code":"KeyA",
        "key":"a", "location":0, "metaState":15,
    });
    for (packet, has_right) in [(linux, true), (web, false)] {
        let mut runtime = Runtime::new(SizedBox::shrink().into()).unwrap();
        assert!(
            runtime
                .legacy_raw_keyboard()
                .logical_keys_pressed()
                .is_empty()
        );
        runtime.dispatch_key_message(KeyMessage::Raw(decode(&packet)));
        let expected = [
            L::KEY_A,
            L::SHIFT_LEFT,
            L::ALT_LEFT,
            L::CONTROL_LEFT,
            L::META_LEFT,
        ]
        .into_iter()
        .chain(
            [
                L::SHIFT_RIGHT,
                L::ALT_RIGHT,
                L::CONTROL_RIGHT,
                L::META_RIGHT,
            ]
            .into_iter()
            .filter(|_| has_right),
        )
        .collect();
        assert_eq!(
            runtime.legacy_raw_keyboard().logical_keys_pressed(),
            expected
        );
    }
}

#[test]
fn browser_raw_packets_preserve_remapped_caps_lock_and_alt_without_modifier_flags() {
    use incular_core::{Code, LogicalKeyboardKey as L};
    use incular_widgets::RawKeyPlatformData;
    use serde_json::json;

    for (dom_code, dom_key, location, key_code, code, logical) in [
        ("CapsLock", "Backspace", 0, 8, Code::CapsLock, L::BACKSPACE),
        ("AltRight", "AltGraph", 2, 225, Code::AltRight, L::ALT_GRAPH),
        ("AltRight", "Alt", 2, 225, Code::AltRight, L::ALT_RIGHT),
    ] {
        let mut runtime = Runtime::new(SizedBox::shrink().into()).unwrap();
        let received = Rc::new(RefCell::new(Vec::new()));
        let _sub = runtime.add_raw_keyboard_listener({
            let received = received.clone();
            move |event| {
                let Some(RawKeyPlatformData::Web(data)) = event.data() else {
                    panic!("raw observer did not receive the source Web packet");
                };
                received.borrow_mut().push((
                    event.portable().code,
                    data.flutter_logical_key(),
                    data.meta_state,
                ));
            }
        });
        runtime.dispatch_key_message(KeyMessage::Raw(decode(&json!({
            "type":"keydown", "keymap":"web", "code":dom_code,
            "key":dom_key, "location":location, "metaState":0, "keyCode":key_code,
        }))));
        assert_eq!(&*received.borrow(), &[(code, logical, 0)]);
        assert_eq!(
            runtime.legacy_raw_keyboard().logical_keys_pressed(),
            [logical].into_iter().collect(),
            "{dom_code} with reported {dom_key}"
        );
    }
}

#[test]
fn linux_raw_payload_equality_includes_toolkit_and_full_source_fields() {
    use incular_widgets::RawKeyPlatformData;
    use serde_json::json;

    for (name, toolkit, scalar) in [
        ("glfw", LinuxKeyToolkit::Glfw, 0x10ffff),
        ("gtk", LinuxKeyToolkit::Gtk, 113),
    ] {
        let source = decode(&json!({
            "type":"keydown", "keymap":"linux", "toolkit":name,
            "scanCode":0x26, "keyCode":65, "modifiers":0x10, "unicodeScalarValues":scalar,
        }));
        let matching = LinuxRawKeyData {
            toolkit,
            unicode_scalar_values: scalar,
            key_code: 65,
            scan_code: 0x26,
            modifiers: 0x10,
            is_down: true,
            ..LinuxRawKeyData::default()
        };
        assert_eq!(source.data(), Some(&RawKeyPlatformData::Linux(matching)));
        assert_ne!(
            source.data(),
            Some(&RawKeyPlatformData::Linux(LinuxRawKeyData {
                toolkit,
                is_down: true,
                ..LinuxRawKeyData::default()
            }))
        );
        if name == "gtk" {
            assert_ne!(
                source.data(),
                Some(&RawKeyPlatformData::Linux(LinuxRawKeyData {
                    toolkit: LinuxKeyToolkit::Glfw,
                    ..matching
                }))
            );
        }
    }
}
