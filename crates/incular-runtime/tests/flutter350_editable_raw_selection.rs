use std::path::PathBuf;

use incular_config::{Alignment, Constraints, TargetPlatform, TextDirection};
use incular_core::{Code, KeyState, KeyboardEvent, KeyboardKey, Location, NamedKey, Size};
use incular_platform::TransferReadRequest;
use incular_runtime::{FlutterEngineKeyData, FlutterEngineKeyEvent, FlutterKeyTransit, Runtime};
use incular_text::{
    FlutterTextSelection, TextAffinity, TextAlign, TextEditingController, TextStyle,
};
use incular_widgets::{Align, EditableText, SizedBox};
use serde_json::Value;

#[path = "support/flutter_raw_packets.rs"]
mod flutter_raw_packets;

fn typed(packet: &Value, raw: &KeyboardEvent) -> FlutterEngineKeyEvent {
    use Code as C;
    use NamedKey as N;
    let id = packet["physical"].as_u64().unwrap();
    let code = match id {
        0x70004 => C::KeyA,
        0x70006 => C::KeyC,
        0x70019 => C::KeyV,
        0x7001b => C::KeyX,
        0x7002a => C::Backspace,
        0x7004b => C::PageUp,
        0x7004c => C::Delete,
        0x7004e => C::PageDown,
        0x7004f => C::ArrowRight,
        0x70050 => C::ArrowLeft,
        0x70051 => C::ArrowDown,
        0x70052 => C::ArrowUp,
        0x700e0 => C::ControlLeft,
        0x700e1 => C::ShiftLeft,
        0x700e2 => C::AltLeft,
        0x700e3 => C::MetaLeft,
        0x700e4 => C::ControlRight,
        0x700e5 => C::ShiftRight,
        0x700e6 => C::AltRight,
        0x700e7 => C::MetaRight,
        unexpected => panic!("unexpected captured physical key {unexpected:x}"),
    };
    let logical = packet["logical"].as_u64().unwrap();
    let key = match logical {
        0x0100000301 => KeyboardKey::Named(N::ArrowDown),
        0x0100000302 => KeyboardKey::Named(N::ArrowLeft),
        0x0100000303 => KeyboardKey::Named(N::ArrowRight),
        0x0100000304 => KeyboardKey::Named(N::ArrowUp),
        0x0100000307 => KeyboardKey::Named(N::PageDown),
        0x0100000308 => KeyboardKey::Named(N::PageUp),
        0x0100000008 => KeyboardKey::Named(N::Backspace),
        0x010000007f => KeyboardKey::Named(N::Delete),
        0x0200000100 | 0x0200000101 => KeyboardKey::Named(N::Control),
        0x0200000102 | 0x0200000103 => KeyboardKey::Named(N::Shift),
        0x0200000104 | 0x0200000105 => KeyboardKey::Named(N::Alt),
        0x0200000106 | 0x0200000107 => KeyboardKey::Named(N::Meta),
        letter @ (0x61 | 0x63 | 0x76 | 0x78) => {
            KeyboardKey::Character(char::from_u32(letter as u32).unwrap().to_string())
        }
        unexpected => panic!("unexpected captured logical key {unexpected:x}"),
    };
    let location = match code {
        C::ControlLeft | C::ShiftLeft | C::AltLeft | C::MetaLeft => Location::Left,
        C::ControlRight | C::ShiftRight | C::AltRight | C::MetaRight => Location::Right,
        _ => Location::Standard,
    };
    let kind = packet["type"].as_str().unwrap();
    FlutterEngineKeyEvent::new(
        KeyboardEvent {
            key,
            code,
            location,
            modifiers: raw.modifiers,
            state: if kind == "up" {
                KeyState::Up
            } else {
                KeyState::Down
            },
            repeat: kind == "repeat",
            is_composing: false,
        },
        packet["synthesized"].as_bool().unwrap(),
    )
}

fn selection(state: &Value) -> FlutterTextSelection {
    FlutterTextSelection {
        base_offset: state["base"].as_i64().unwrap(),
        extent_offset: state["extent"].as_i64().unwrap(),
        affinity: match state["affinity"].as_str().unwrap() {
            "upstream" => TextAffinity::Upstream,
            "downstream" => TextAffinity::Downstream,
            unexpected => panic!("unknown affinity {unexpected}"),
        },
        is_directional: false,
    }
}

#[test]
fn pinned_raw_and_combined_transcripts_edit_the_mounted_widget() {
    let Some(directory) = std::env::var_os("INCULAR_EDITABLE_RAW_TRANSCRIPTS") else {
        return;
    };
    let directory = PathBuf::from(directory);
    let font = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH")
        .expect("provide the pinned FlutterTest font");
    let family = "Complete Raw Editable FlutterTest";
    incular_text::register_application_font_as(family, std::fs::read(font).unwrap());
    let mut failures = Vec::new();
    for (name, platform) in [
        ("android", TargetPlatform::Android),
        ("fuchsia", TargetPlatform::Fuchsia),
        ("iOS", TargetPlatform::Ios),
        ("linux", TargetPlatform::Linux),
        ("macOS", TargetPlatform::MacOs),
        ("windows", TargetPlatform::Windows),
    ] {
        for mode in ["rawKeyData", "keyDataThenRawKeyData"] {
            let path = directory.join(format!("editor-raw-{name}-{mode}.json"));
            let profile: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            assert_eq!(profile["platform"], name);
            assert_eq!(profile["mode"], mode);
            let steps = profile["steps"].as_array().unwrap();
            assert_eq!(steps.len(), if name == "iOS" { 38 } else { 41 });
            let editor = TextEditingController::new();
            let focus = incular_widgets::FocusNode::new();
            let field = EditableText::new(editor.clone())
                .focus_node(focus.clone())
                .autofocus(true)
                .text_direction(TextDirection::Ltr)
                .max_lines(Some(10))
                .text_align(TextAlign::Right)
                .style(TextStyle::new().font_family(family).font_size(14.));
            let mut runtime = Runtime::new(
                Align::new(
                    Alignment::TOP_LEFT,
                    SizedBox::new().width(400.).child(field),
                )
                .into(),
            )
            .unwrap();
            runtime.set_text_target_platform(platform);
            runtime.set_clipboard_text(steps[0]["clipboard"].as_str().unwrap());
            let constraints = Constraints::tight(Size::new(800., 600.));
            let frame = |runtime: &mut Runtime| {
                runtime.run_frame(constraints).unwrap();
            };
            frame(&mut runtime);
            assert!(focus.has_primary_focus());
            let mut transit = FlutterKeyTransit::default();
            let mut previous_after: Option<&Value> = None;
            for (index, step) in steps.iter().enumerate() {
                let before = &step["before"];
                // The original explicitly resets its controller before the
                // Backspace steps. Replay those writes, not failed results.
                if previous_after != Some(before) {
                    editor.set_text(before["text"].as_str().unwrap());
                    assert!(editor.set_flutter_selection_utf16(selection(before)));
                    frame(&mut runtime);
                }
                for packet in step["packets"].as_array().unwrap() {
                    let raw = flutter_raw_packets::decode(&packet["raw"]);
                    if mode != "rawKeyData" {
                        let typed_events = packet["typed"].as_array().unwrap();
                        assert_eq!(
                            typed_events.len(),
                            1,
                            "the full Flutter key-data packet was captured"
                        );
                        for entry in typed_events {
                            transit.handle_key_data(
                                FlutterEngineKeyData::Event(typed(entry, raw.portable())),
                                |message| runtime.dispatch_key_message(message),
                            );
                        }
                    }
                    transit.handle_raw_key(raw, |message| runtime.dispatch_key_message(message));
                    frame(&mut runtime);
                }
                let after = &step["after"];
                let actual = editor.flutter_selection();
                let expected = selection(after);
                let clipboard = runtime
                    .read_clipboard(TransferReadRequest::all())
                    .unwrap()
                    .plain_text_value()
                    .unwrap();
                if actual != expected
                    || editor.text() != after["text"].as_str().unwrap()
                    || clipboard.as_deref() != step["clipboard"].as_str()
                {
                    failures.push(format!(
                        "{name}/{mode} step {} {:?}: {actual:?} vs {expected:?}, text {:?} vs {:?}, clipboard {:?} vs {:?}",
                        index + 1, step["keys"], editor.text(), after["text"], clipboard, step["clipboard"],
                    ));
                    break;
                }
                assert!(focus.has_primary_focus());
                previous_after = Some(after);
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
