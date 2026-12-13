use incular_core::{
    DiagnosticsNode, DiagnosticsProperty, KeyboardKey, LogicalKeyboardKey, Modifiers,
};

use super::{
    CharacterActivator, CommandId, ErasedIntent, LogicalKeySet, ShortcutActivator, Shortcuts,
    SingleActivator,
};

fn logical_label(key: &KeyboardKey) -> String {
    if let KeyboardKey::Character(value) = key {
        let mut chars = value.chars();
        if let Some(ch) = chars.next()
            && chars.next().is_none()
            && let Some(name) = LogicalKeyboardKey::new(ch.to_ascii_lowercase() as u64).debug_name()
        {
            return name.into_owned();
        }
        return format!("Key {}", value.to_uppercase());
    }
    if let KeyboardKey::Named(named) = key {
        return match named {
            incular_core::NamedKey::ArrowLeft => "Arrow Left".into(),
            incular_core::NamedKey::ArrowRight => "Arrow Right".into(),
            incular_core::NamedKey::ArrowUp => "Arrow Up".into(),
            incular_core::NamedKey::ArrowDown => "Arrow Down".into(),
            incular_core::NamedKey::PageUp => "Page Up".into(),
            incular_core::NamedKey::PageDown => "Page Down".into(),
            _ => format!("{named:?}"),
        };
    }
    format!("{key:?}")
}

fn modifier_labels(modifiers: Modifiers, order: &[(Modifiers, &str)]) -> Vec<String> {
    order
        .iter()
        .filter(|&&(modifier, _)| modifiers.contains(modifier))
        .map(|&(_, label)| label.to_owned())
        .collect()
}

fn properties(name: &str, value: String, include_repeats: bool) -> Vec<DiagnosticsNode> {
    let mut result = vec![DiagnosticsNode::property(&DiagnosticsProperty::new(
        name,
        Some(value),
    ))];
    if !include_repeats {
        result.push(DiagnosticsNode::property(&DiagnosticsProperty::flag(
            "includeRepeats",
            Some(false),
            None,
            Some("excluding repeats"),
        )));
    }
    result
}

impl LogicalKeySet {
    /// Describes the canonical chord with modifiers ahead of ordinary keys.
    #[must_use]
    pub fn debug_describe_keys(&self) -> String {
        let mut keys: Vec<_> = self
            .keys
            .iter()
            .map(|key| (Self::modifier_of(key).is_none(), logical_label(key)))
            .collect();
        keys.sort_unstable();
        keys.into_iter()
            .map(|(_, label)| label)
            .collect::<Vec<_>>()
            .join(" + ")
    }

    #[must_use]
    pub fn debug_properties(&self) -> Vec<DiagnosticsNode> {
        properties("keys", self.debug_describe_keys(), true)
    }
}

impl SingleActivator {
    /// Flutter-style description of a logical key and its exact modifiers.
    #[must_use]
    pub fn debug_describe_keys(&self) -> String {
        if !cfg!(debug_assertions) {
            return String::new();
        }
        let mut parts = modifier_labels(
            self.modifiers,
            &[
                (Modifiers::CONTROL, "Control"),
                (Modifiers::ALT, "Alt"),
                (Modifiers::META, "Meta"),
                (Modifiers::SHIFT, "Shift"),
            ],
        );
        parts.push(logical_label(&self.trigger));
        parts.join(" + ")
    }

    #[must_use]
    pub fn debug_properties(&self) -> Vec<DiagnosticsNode> {
        properties("keys", self.debug_describe_keys(), self.include_repeats)
    }
}

impl CharacterActivator {
    /// Flutter-style description of a produced character and its modifiers.
    #[must_use]
    pub fn debug_describe_keys(&self) -> String {
        if !cfg!(debug_assertions) {
            return String::new();
        }
        let mut parts = Vec::new();
        for (enabled, name) in [
            (self.alt, "Alt"),
            (self.control, "Control"),
            (self.meta, "Meta"),
        ] {
            if enabled {
                parts.push(name.to_owned());
            }
        }
        parts.push(format!("'{}'", self.character));
        parts.join(" + ")
    }

    #[must_use]
    pub fn debug_properties(&self) -> Vec<DiagnosticsNode> {
        properties(
            "character",
            self.debug_describe_keys(),
            self.include_repeats,
        )
    }
}

/// One real, typed activation entry inspected without running its action.
#[doc(hidden)]
pub struct ShortcutBindingDiagnostic {
    pub keys: String,
    pub activator: ShortcutActivator,
    pub activator_type: &'static str,
    pub activator_id: usize,
    pub command_type: &'static str,
    pub command_id: usize,
    pub intent: ErasedIntent,
}

impl<C: CommandId> Shortcuts<C> {
    /// Snapshots the effective Flutter-style activator bindings in order.
    #[doc(hidden)]
    #[must_use]
    pub fn describe_activator_bindings(&self) -> Vec<ShortcutBindingDiagnostic> {
        let mut seen = std::collections::HashSet::new();
        self.scopes
            .iter()
            .rev()
            .flat_map(|scope| &scope.activators)
            .filter(|(activator, _)| seen.insert(activator.clone()))
            .map(|(activator, intent)| {
                let (activator_type, keys) = match activator {
                    ShortcutActivator::LogicalSet(set) => {
                        ("LogicalKeySet", set.debug_describe_keys())
                    }
                    ShortcutActivator::Single(single) => {
                        ("SingleActivator", single.debug_describe_keys())
                    }
                    ShortcutActivator::Character(character) => {
                        ("CharacterActivator", character.debug_describe_keys())
                    }
                    _ => ("ShortcutActivator", format!("{activator:?}")),
                };
                ShortcutBindingDiagnostic {
                    keys,
                    activator: activator.clone(),
                    activator_type,
                    activator_id: std::ptr::from_ref(activator) as usize,
                    command_type: std::any::type_name::<C>(),
                    command_id: std::ptr::from_ref(intent) as usize,
                    intent: ErasedIntent::from_intent(intent),
                }
            })
            .collect()
    }
}
