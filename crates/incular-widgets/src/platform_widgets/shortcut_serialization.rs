//! Flutter-compatible shortcut arguments for a platform menu delegate.

use incular_core::LogicalKeyboardKey;
use serde_json::{Value, json};

use super::ShortcutModifiers;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum ShortcutTrigger {
    Character(String),
    Key(LogicalKeyboardKey),
}

/// Serializable shortcut description for the platform menu wire format.
/// Its modifier mask is wire data, not the native `ShortcutModifiers` bits.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ShortcutSerialization {
    trigger: ShortcutTrigger,
    modifiers: ShortcutModifiers,
}

impl ShortcutSerialization {
    /// A character shortcut accepts one UTF-16 code unit, as Flutter does.
    #[must_use]
    pub fn character(character: impl Into<String>) -> Self {
        let character = character.into();
        debug_assert_eq!(
            character.encode_utf16().count(),
            1,
            "expected one character"
        );
        Self {
            trigger: ShortcutTrigger::Character(character),
            modifiers: ShortcutModifiers::empty(),
        }
    }

    /// Serializes a logical key; modifiers themselves cannot be triggers.
    #[must_use]
    pub fn modifier(trigger: LogicalKeyboardKey) -> Self {
        use LogicalKeyboardKey as Key;
        debug_assert!(
            !matches!(
                trigger,
                Key::ALT
                    | Key::ALT_LEFT
                    | Key::ALT_RIGHT
                    | Key::CONTROL
                    | Key::CONTROL_LEFT
                    | Key::CONTROL_RIGHT
                    | Key::META
                    | Key::META_LEFT
                    | Key::META_RIGHT
                    | Key::SHIFT
                    | Key::SHIFT_LEFT
                    | Key::SHIFT_RIGHT
            ),
            "use modifier flags instead of a modifier key as the trigger"
        );
        Self {
            trigger: ShortcutTrigger::Key(trigger),
            modifiers: ShortcutModifiers::empty(),
        }
    }

    /// Character activators have no separate Shift flag; the character
    /// itself conveys the shift choice from the keyboard layout.
    #[must_use]
    pub fn modifiers(mut self, mut modifiers: ShortcutModifiers) -> Self {
        if matches!(self.trigger, ShortcutTrigger::Character(_)) {
            debug_assert!(!modifiers.contains(ShortcutModifiers::SHIFT));
            modifiers.remove(ShortcutModifiers::SHIFT);
        }
        self.modifiers = modifiers;
        self
    }

    #[must_use]
    pub fn to_channel_representation(&self) -> Value {
        let flags = self.modifiers;
        let bits = u8::from(flags.contains(ShortcutModifiers::META))
            | (u8::from(flags.contains(ShortcutModifiers::SHIFT)) << 1)
            | (u8::from(flags.contains(ShortcutModifiers::ALT)) << 2)
            | (u8::from(flags.contains(ShortcutModifiers::CONTROL)) << 3);
        match &self.trigger {
            ShortcutTrigger::Character(character) => json!({
                "shortcutCharacter": character, "shortcutModifiers": bits,
            }),
            ShortcutTrigger::Key(key) => json!({
                "shortcutTrigger": key.key_id(), "shortcutModifiers": bits,
            }),
        }
    }
}
