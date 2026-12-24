//! The soft keyboard, hardware keys, the back button and the clipboard.
//!
//! Text input follows Flutter's Android embedding (`TextInputPlugin`,
//! `InputConnectionAdaptor`): the engine owns the field's value, and Kotlin
//! keeps a mirror `Editable` the input method edits. After each input method
//! edit Kotlin reports the mirror's whole state ([`native_editing_state`]),
//! and the runtime applies the difference as a user edit. The runtime's
//! [`TextInputCommand`]s attach the mirror to a field, update it after the
//! app changes the field, and show or hide the keyboard. Offsets cross JNI in
//! UTF-16 code units, as Java strings count them.

use super::java::{self, Arg};
use incular_core::{Code, InputEvent, KeyState, KeyboardEvent, KeyboardKey, Modifiers, NamedKey};
use incular_mobile::text_offsets::{utf8_offset, utf16_offset};
use incular_platform::{
    CapabilitySupport, Clipboard, ClipboardCapabilities, ClipboardError, ClipboardWriteReport,
    DataTransfer, KeyboardInputSource, KeyboardInsertedContent, PlatformEvent, TextInputAction,
    TextInputClientId, TextInputCommand, TextInputConfiguration, TextInputState, TextInputType,
    TransferData, TransferFormat, TransferFormatCapabilities, TransferReadRequest,
    autofill::AutofillFieldId, flutter_android_autofill_hint,
};
use jni_sys::{JNIEnv, jboolean, jbyteArray, jclass, jint, jlong, jstring};
use std::cell::Cell;

#[derive(Clone, Copy)]
struct EditableClient {
    id: TextInputClientId,
    input_type: TextInputType,
}

thread_local! {
    /// The native input session. Ignore messages from retired connections
    /// before decoding their text or invoking Java.
    static EDITABLE_CLIENT: Cell<Option<EditableClient>> = const { Cell::new(None) };
}

fn attached_client(id: TextInputClientId) -> Option<EditableClient> {
    EDITABLE_CLIENT.get().filter(|active| active.id == id)
}

fn java_client_id(id: TextInputClientId) -> jlong {
    jlong::from_ne_bytes(id.0.to_ne_bytes())
}

fn native_client_id(id: jlong) -> TextInputClientId {
    TextInputClientId(u64::from_ne_bytes(id.to_ne_bytes()))
}

/// Applies the runtime's queued text input commands to the Kotlin side.
pub(super) fn apply(commands: Vec<TextInputCommand>) {
    for command in commands {
        match command {
            TextInputCommand::SetClient {
                configuration,
                state,
                ..
            } => {
                let editable = configuration.enabled && !configuration.read_only;
                EDITABLE_CLIENT.set(editable.then_some(EditableClient {
                    id: configuration.client,
                    input_type: configuration.input_type,
                }));
                if !editable {
                    // Flutter opens no input connection for a read-only field.
                    hide(true);
                    continue;
                }
                let (text, selection_start, selection_end, composing_start, composing_end) =
                    utf16_state(&state);
                let locale_tags = configuration.traits.hint_locales.as_ref().map(|locales| {
                    locales
                        .iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join(",")
                });
                let content_types = configuration
                    .traits
                    .content_mime_types
                    .as_ref()
                    .map(|types| types.join(","));
                java::call_void(
                    c"showTextInput",
                    c"(JIILjava/lang/String;IIIILjava/lang/String;Ljava/lang/String;)V",
                    &[
                        Arg::Long(java_client_id(configuration.client)),
                        Arg::Int(incular_platform::flutter_android_input_type(&configuration)),
                        Arg::Int(ime_options(&configuration)),
                        Arg::Str(text),
                        Arg::Int(selection_start),
                        Arg::Int(selection_end),
                        Arg::Int(composing_start),
                        Arg::Int(composing_end),
                        Arg::OptionalStr(locale_tags.as_deref()),
                        Arg::OptionalStr(content_types.as_deref()),
                    ],
                );
            }
            TextInputCommand::Update { client, state } => {
                if attached_client(client).is_none() {
                    continue;
                }
                let (text, selection_start, selection_end, composing_start, composing_end) =
                    utf16_state(&state);
                java::call_void(
                    c"updateTextInput",
                    c"(Ljava/lang/String;IIII)V",
                    &[
                        Arg::Str(text),
                        Arg::Int(selection_start),
                        Arg::Int(selection_end),
                        Arg::Int(composing_start),
                        Arg::Int(composing_end),
                    ],
                );
            }
            TextInputCommand::Show { client } => match attached_client(client) {
                Some(active) if active.input_type.uses_system_keyboard() => {
                    java::call_void(c"showSoftInput", c"()V", &[])
                }
                Some(_) => hide(false),
                None => {}
            },
            TextInputCommand::SetCaretRect { .. } => {}
            TextInputCommand::FinishAutofillContext { action } => {
                java::call_void(
                    c"finishAutofillContext",
                    c"(Z)V",
                    &[Arg::Bool(action.should_save())],
                );
            }
            TextInputCommand::Hide { client } => {
                if attached_client(client).is_some() {
                    hide(false);
                }
            }
            TextInputCommand::Clear { client } => {
                if attached_client(client).is_some() {
                    EDITABLE_CLIENT.set(None);
                    hide(true);
                }
            }
        }
    }
}

/// Hides the keyboard; `detach` also drops the field from the input method.
fn hide(detach: bool) {
    java::call_void(c"hideTextInput", c"(Z)V", &[Arg::Bool(detach)]);
}

/// The state's text with UTF-16 selection and composing offsets; -1 for no
/// composing range.
fn utf16_state(state: &TextInputState) -> (&str, jint, jint, jint, jint) {
    let text = &*state.text;
    let offset = |utf8: usize| jint::try_from(utf16_offset(text, utf8)).unwrap_or(jint::MAX);
    let (composing_start, composing_end) = state
        .composing
        .map_or((-1, -1), |(start, end)| (offset(start), offset(end)));
    (
        text,
        offset(state.selection_start),
        offset(state.selection_end),
        composing_start,
        composing_end,
    )
}

/// Flutter `TextInputPlugin.createInputConnection`'s `imeOptions`.
fn ime_options(configuration: &TextInputConfiguration) -> jint {
    const FLAG_NO_PERSONALIZED_LEARNING: jint = 0x100_0000;
    const FLAG_NO_FULLSCREEN: jint = 0x200_0000;
    let action = configuration.action.android_ime_action();
    let mut options = FLAG_NO_FULLSCREEN | action;
    if !configuration.traits.enable_ime_personalized_learning {
        options |= FLAG_NO_PERSONALIZED_LEARNING;
    }
    options
}

/// The mirror's state after an input method edit. Offsets are UTF-16; a
/// composing start of -1 means none.
pub(super) extern "system" fn native_editing_state(
    env: *mut JNIEnv,
    _class: jclass,
    client: jlong,
    text: jstring,
    selection_start: jint,
    selection_end: jint,
    composing_start: jint,
    composing_end: jint,
) {
    let client = native_client_id(client);
    if attached_client(client).is_none() {
        return;
    }
    // SAFETY: JNI passes a valid env and a local `String` reference.
    let Some(text) = (unsafe { java::string_from_java(env, text) }) else {
        return;
    };
    let offset = |utf16: jint| utf8_offset(&text, usize::try_from(utf16).unwrap_or(0));
    let composing = (composing_start >= 0 && composing_end > composing_start)
        .then(|| (offset(composing_start), offset(composing_end)));
    let (selection_start, selection_end) = (offset(selection_start), offset(selection_end));
    let state = TextInputState {
        text: text.into(),
        selection_start,
        selection_end,
        composing,
    };
    super::with_shell(|shell| {
        shell
            .engine
            .platform_event(PlatformEvent::TextEditingStateForClient { client, state });
    });
}

/// Names the fields of the form being filled in to Kotlin, which shows them
/// to the password manager.
pub(super) extern "system" fn native_autofill_fields(_env: *mut JNIEnv, _class: jclass) {
    let mut fields = Vec::new();
    let mut density = 1.0;
    super::with_shell(|shell| {
        fields = shell.engine.autofill_fields();
        density = shell.density;
    });
    for field in fields {
        let hints = field
            .traits
            .autofill_hints
            .unwrap_or_default()
            .iter()
            .map(|hint| flutter_android_autofill_hint(hint))
            .collect::<Vec<_>>()
            .join("\n");
        let pixels = |logical: f32| Arg::Int((logical * density).round() as i32);
        let corner = field.bounds.origin;
        java::call_void(
            c"addAutofillField",
            c"(JZLjava/lang/String;Ljava/lang/String;Ljava/lang/String;IIII)V",
            &[
                Arg::Long(jlong::from_ne_bytes(field.id.0.to_ne_bytes())),
                Arg::Bool(field.client.is_some()),
                Arg::Str(&hints),
                Arg::OptionalStr(field.placeholder.as_deref()),
                Arg::Str(&field.text),
                pixels(corner.x),
                pixels(corner.y),
                pixels(corner.x + field.bounds.size.width),
                pixels(corner.y + field.bounds.size.height),
            ],
        );
    }
}

/// The password manager filled a field in.
pub(super) extern "system" fn native_autofill(
    env: *mut JNIEnv,
    _class: jclass,
    field: jlong,
    text: jstring,
) {
    // SAFETY: JNI passes a valid env and a local `String` reference.
    let Some(text) = (unsafe { java::string_from_java(env, text) }) else {
        return;
    };
    let field = AutofillFieldId(u64::from_ne_bytes(field.to_ne_bytes()));
    super::with_shell(|shell| shell.engine.autofill(vec![(field, text)]));
}

/// A picture the user picked in the keyboard. Returns whether the field took
/// it.
pub(super) extern "system" fn native_keyboard_content(
    env: *mut JNIEnv,
    _class: jclass,
    client: jlong,
    mime_type: jstring,
    uri: jstring,
    data: jbyteArray,
) -> jboolean {
    let client = native_client_id(client);
    if attached_client(client).is_none() {
        return 0;
    }
    // SAFETY: JNI passes this thread's environment and valid references.
    let (mime_type, uri, data) = unsafe {
        (
            java::string_from_java(env, mime_type),
            java::string_from_java(env, uri),
            java::bytes_from_java(env, data),
        )
    };
    let (Some(mime_type), Some(uri)) = (mime_type, uri) else {
        return 0;
    };
    let content = KeyboardInsertedContent {
        mime_type,
        uri,
        data: Some(data),
    };
    let mut taken = false;
    super::with_shell(|shell| taken = shell.engine.insert_keyboard_content(client, content));
    jboolean::from(taken)
}

/// The keyboard's action key (`EditorInfo.IME_ACTION_*`), as Flutter's
/// `InputConnectionAdaptor.performEditorAction` maps it.
pub(super) extern "system" fn native_editor_action(
    _env: *mut JNIEnv,
    _class: jclass,
    client: jlong,
    action: jint,
) {
    let client = native_client_id(client);
    if attached_client(client).is_none() {
        return;
    }
    let action = match action {
        1 => TextInputAction::Newline,
        2 => TextInputAction::Go,
        3 => TextInputAction::Search,
        4 => TextInputAction::Send,
        5 => TextInputAction::Next,
        6 => TextInputAction::Done,
        7 => TextInputAction::Previous,
        _ => TextInputAction::Unspecified,
    };
    super::with_shell(|shell| {
        shell
            .engine
            .platform_event(PlatformEvent::TextInputActionForClient { client, action });
    });
}

/// A hardware key (`KeyEvent`). Returns whether the app used it. The system
/// gets the others, as Flutter's `KeyboardManager` hands them back, and moves
/// the focus or plays media with them. A printable key the app left alone
/// types its character.
pub(super) extern "system" fn native_key(
    _env: *mut JNIEnv,
    _class: jclass,
    down: jboolean,
    key_code: jint,
    unicode: jint,
    meta_state: jint,
    repeat: jboolean,
    flags: jint,
    device_id: jint,
) -> jboolean {
    let character = u32::try_from(unicode)
        .ok()
        .and_then(char::from_u32)
        .filter(|character| !character.is_control());
    // A key without a physical mapping still types its character, as Flutter's
    // `InputConnectionAdaptor` does; a key with neither stays with the system.
    let (code, named) = match key_code_to_code(key_code) {
        Some(mapped) => mapped,
        None if character.is_some() => (Code::Unidentified, None),
        None => return 0,
    };
    let modifiers = modifiers(meta_state);
    let key = match (named, character) {
        (Some(named), _) => KeyboardKey::Named(named),
        (None, Some(character)) => KeyboardKey::Character(character.to_string()),
        (None, None) => KeyboardKey::Named(NamedKey::Unidentified),
    };
    let state = if down != 0 {
        KeyState::Down
    } else {
        KeyState::Up
    };
    let event = KeyboardEvent {
        state,
        key,
        code,
        modifiers,
        repeat: repeat != 0,
        ..KeyboardEvent::default()
    };
    // Android gives no character for a shortcut such as Ctrl+A. One that comes
    // with a modifier was typed with it, as `@` is with AltGr.
    let typed = character.filter(|_| state == KeyState::Down);
    let source = KeyboardInputSource::from_android(flags, device_id);
    let mut used = false;
    super::with_shell(|shell| {
        used = shell.engine.key(event, source);
        if used {
            return;
        }
        if let Some(character) = typed {
            shell
                .engine
                .platform_event(PlatformEvent::Input(InputEvent::Text(
                    character.to_string(),
                )));
            used = EDITABLE_CLIENT.get().is_some();
        }
    });
    jboolean::from(used)
}

/// Offers an IME-generated horizontal key to the current Rust focus route.
pub(super) extern "system" fn native_ime_horizontal_key(
    _env: *mut JNIEnv,
    _class: jclass,
    client: jlong,
    left: jboolean,
    down: jboolean,
    meta_state: jint,
    repeat: jboolean,
) -> jboolean {
    let client = native_client_id(client);
    if attached_client(client).is_none() {
        return 1;
    }
    let (code, named) = if left != 0 {
        (Code::ArrowLeft, NamedKey::ArrowLeft)
    } else {
        (Code::ArrowRight, NamedKey::ArrowRight)
    };
    let event = KeyboardEvent {
        state: if down != 0 {
            KeyState::Down
        } else {
            KeyState::Up
        },
        key: KeyboardKey::Named(named),
        code,
        modifiers: modifiers(meta_state),
        repeat: repeat != 0,
        ..KeyboardEvent::default()
    };
    let mut handled = true;
    super::with_shell(|shell| handled = shell.engine.ime_key(client, event));
    jboolean::from(handled)
}

/// The back button or a committed back gesture. Returns whether the app
/// used it; otherwise the activity finishes, as Flutter's
/// `SystemNavigator.pop` does.
pub(super) extern "system" fn native_back(_env: *mut JNIEnv, _class: jclass) -> jboolean {
    let mut handled = false;
    super::with_shell(|shell| handled = shell.engine.back_button());
    jboolean::from(handled)
}

/// `KeyEvent.META_*` bits.
fn modifiers(meta_state: jint) -> Modifiers {
    let mut modifiers = Modifiers::empty();
    for (bit, modifier) in [
        (0x1, Modifiers::SHIFT),
        (0x2, Modifiers::ALT),
        (0x1000, Modifiers::CONTROL),
        (0x1_0000, Modifiers::META),
        (0x10_0000, Modifiers::CAPS_LOCK),
    ] {
        if meta_state & bit != 0 {
            modifiers |= modifier;
        }
    }
    modifiers
}

/// The physical key of an Android `KeyEvent.KEYCODE_*`, with its named key
/// when it types no character.
fn key_code_to_code(key_code: jint) -> Option<(Code, Option<NamedKey>)> {
    const LETTERS: [Code; 26] = [
        Code::KeyA,
        Code::KeyB,
        Code::KeyC,
        Code::KeyD,
        Code::KeyE,
        Code::KeyF,
        Code::KeyG,
        Code::KeyH,
        Code::KeyI,
        Code::KeyJ,
        Code::KeyK,
        Code::KeyL,
        Code::KeyM,
        Code::KeyN,
        Code::KeyO,
        Code::KeyP,
        Code::KeyQ,
        Code::KeyR,
        Code::KeyS,
        Code::KeyT,
        Code::KeyU,
        Code::KeyV,
        Code::KeyW,
        Code::KeyX,
        Code::KeyY,
        Code::KeyZ,
    ];
    const DIGITS: [Code; 10] = [
        Code::Digit0,
        Code::Digit1,
        Code::Digit2,
        Code::Digit3,
        Code::Digit4,
        Code::Digit5,
        Code::Digit6,
        Code::Digit7,
        Code::Digit8,
        Code::Digit9,
    ];
    const NUMPAD_DIGITS: [Code; 10] = [
        Code::Numpad0,
        Code::Numpad1,
        Code::Numpad2,
        Code::Numpad3,
        Code::Numpad4,
        Code::Numpad5,
        Code::Numpad6,
        Code::Numpad7,
        Code::Numpad8,
        Code::Numpad9,
    ];
    const FUNCTION: [(Code, NamedKey); 12] = [
        (Code::F1, NamedKey::F1),
        (Code::F2, NamedKey::F2),
        (Code::F3, NamedKey::F3),
        (Code::F4, NamedKey::F4),
        (Code::F5, NamedKey::F5),
        (Code::F6, NamedKey::F6),
        (Code::F7, NamedKey::F7),
        (Code::F8, NamedKey::F8),
        (Code::F9, NamedKey::F9),
        (Code::F10, NamedKey::F10),
        (Code::F11, NamedKey::F11),
        (Code::F12, NamedKey::F12),
    ];
    let index = |first: jint| usize::try_from(key_code - first).ok();
    let named = |code, named| Some((code, Some(named)));
    match key_code {
        7..=16 => Some((DIGITS[index(7)?], None)),
        29..=54 => Some((LETTERS[index(29)?], None)),
        131..=142 => FUNCTION
            .get(index(131)?)
            .map(|&(code, key)| (code, Some(key))),
        19 => named(Code::ArrowUp, NamedKey::ArrowUp),
        20 => named(Code::ArrowDown, NamedKey::ArrowDown),
        21 => named(Code::ArrowLeft, NamedKey::ArrowLeft),
        22 => named(Code::ArrowRight, NamedKey::ArrowRight),
        144..=153 => Some((NUMPAD_DIGITS[index(144)?], None)),
        154 => Some((Code::NumpadDivide, None)),
        155 => Some((Code::NumpadMultiply, None)),
        156 => Some((Code::NumpadSubtract, None)),
        157 => Some((Code::NumpadAdd, None)),
        158 => Some((Code::NumpadDecimal, None)),
        159 => Some((Code::NumpadComma, None)),
        161 => Some((Code::NumpadEqual, None)),
        162 => Some((Code::NumpadParenLeft, None)),
        163 => Some((Code::NumpadParenRight, None)),
        55 => Some((Code::Comma, None)),
        56 => Some((Code::Period, None)),
        57 => named(Code::AltLeft, NamedKey::Alt),
        58 => named(Code::AltRight, NamedKey::Alt),
        59 => named(Code::ShiftLeft, NamedKey::Shift),
        60 => named(Code::ShiftRight, NamedKey::Shift),
        61 => named(Code::Tab, NamedKey::Tab),
        62 => Some((Code::Space, None)),
        66 => named(Code::Enter, NamedKey::Enter),
        67 => named(Code::Backspace, NamedKey::Backspace),
        68 => Some((Code::Backquote, None)),
        69 => Some((Code::Minus, None)),
        70 => Some((Code::Equal, None)),
        71 => Some((Code::BracketLeft, None)),
        72 => Some((Code::BracketRight, None)),
        73 => Some((Code::Backslash, None)),
        74 => Some((Code::Semicolon, None)),
        75 => Some((Code::Quote, None)),
        76 => Some((Code::Slash, None)),
        85 => named(Code::MediaPlayPause, NamedKey::MediaPlayPause),
        92 => named(Code::PageUp, NamedKey::PageUp),
        93 => named(Code::PageDown, NamedKey::PageDown),
        111 => named(Code::Escape, NamedKey::Escape),
        112 => named(Code::Delete, NamedKey::Delete),
        113 => named(Code::ControlLeft, NamedKey::Control),
        114 => named(Code::ControlRight, NamedKey::Control),
        117 => named(Code::MetaLeft, NamedKey::Meta),
        118 => named(Code::MetaRight, NamedKey::Meta),
        122 => named(Code::Home, NamedKey::Home),
        123 => named(Code::End, NamedKey::End),
        124 => named(Code::Insert, NamedKey::Insert),
        160 => named(Code::NumpadEnter, NamedKey::Enter),
        _ => None,
    }
}

/// The system clipboard (`ClipboardManager`), plain text only, as Flutter's
/// `Clipboard` on Android.
pub(super) struct AndroidClipboard;

impl Clipboard for AndroidClipboard {
    fn capabilities(&self) -> ClipboardCapabilities {
        let formats = TransferFormatCapabilities {
            plain_text: CapabilitySupport::Supported,
            ..TransferFormatCapabilities::all(CapabilitySupport::Unsupported)
        };
        ClipboardCapabilities {
            read: formats,
            write: formats,
            lazy_write: CapabilitySupport::Unsupported,
        }
    }

    fn read(&mut self, request: TransferReadRequest) -> Result<DataTransfer, ClipboardError> {
        let text = java::call_string(c"clipboardText", c"()Ljava/lang/String;", &[])
            .ok_or(ClipboardError::Unavailable)?;
        let filtered = DataTransfer::plain_text(text).filtered(&request);
        if filtered.is_empty() {
            Err(ClipboardError::Unavailable)
        } else {
            Ok(filtered)
        }
    }

    fn write(&mut self, transfer: DataTransfer) -> Result<ClipboardWriteReport, ClipboardError> {
        let Some(TransferData::Text(text)) = transfer.materialize(&TransferFormat::PlainText)?
        else {
            return Err(transfer.formats().into_iter().next().map_or(
                ClipboardError::Unavailable,
                ClipboardError::UnsupportedFormat,
            ));
        };
        java::call_void(
            c"setClipboardText",
            c"(Ljava/lang/String;)V",
            &[Arg::Str(&text)],
        );
        let mut report = ClipboardWriteReport::all_written(vec![TransferFormat::PlainText]);
        report.skipped = transfer
            .formats()
            .into_iter()
            .filter(|format| *format != TransferFormat::PlainText)
            .collect();
        Ok(report)
    }

    /// `ClipboardManager.hasPrimaryClip`, which Android does not report to
    /// the user as a read.
    fn has_text(&mut self) -> bool {
        java::call_bool(c"clipboardHasText", c"()Z", &[])
    }
}
