use incular_core::KeyState;
use incular_widgets::{
    AndroidRawKeyData, AppleKeyPlatform, AppleRawKeyData, FuchsiaRawKeyData, LinuxKeyToolkit,
    LinuxRawKeyData, RawKeyEvent, WebRawKeyData, WindowsRawKeyData,
};
use serde_json::Value;

// A fixture adapter only. Each packet is decoded by the real Incular
// platform datatype and sent through the live raw-key runtime ingress.
pub(crate) fn decode(packet: &Value) -> RawKeyEvent {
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
