use incular_core::LogicalKeyboardKey;
use incular_widgets::{ShortcutModifiers as Mods, ShortcutSerialization};
use serde_json::json;

/// platform_menu_bar_test.dart:218
#[test]
fn character_shortcuts_encode_a_character_and_the_flutter_modifier_mask() {
    assert_eq!(
        ShortcutSerialization::character("?").to_channel_representation(),
        json!({"shortcutCharacter": "?", "shortcutModifiers": 0})
    );
    assert_eq!(
        ShortcutSerialization::character("?")
            .modifiers(Mods::ALT | Mods::CONTROL | Mods::META)
            .to_channel_representation(),
        json!({"shortcutCharacter": "?", "shortcutModifiers": 13})
    );
}

/// platform_menu_bar_test.dart:236
#[test]
fn logical_shortcuts_encode_the_home_key_id_and_independent_modifier_bits() {
    for (flags, bits) in [
        (Mods::empty(), 0),
        (Mods::META, 1),
        (Mods::SHIFT, 2),
        (Mods::ALT, 4),
        (Mods::CONTROL, 8),
        (Mods::ALT | Mods::CONTROL | Mods::META | Mods::SHIFT, 15),
    ] {
        assert_eq!(
            ShortcutSerialization::modifier(LogicalKeyboardKey::HOME)
                .modifiers(flags)
                .to_channel_representation(),
            json!({"shortcutTrigger": 0x1_0000_0306_u64, "shortcutModifiers": bits})
        );
    }
}

#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "expected one character")]
fn supplementary_scalar_is_not_a_single_utf16_character() {
    let _ = ShortcutSerialization::character("😀");
}

#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "use modifier flags instead of a modifier key")]
fn modifier_key_is_not_a_logical_trigger() {
    let _ = ShortcutSerialization::modifier(LogicalKeyboardKey::CONTROL_RIGHT);
}
