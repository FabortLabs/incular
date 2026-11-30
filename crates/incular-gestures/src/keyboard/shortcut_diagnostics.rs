use incular_core::{
    DiagnosticsNode, DiagnosticsProperty, KeyboardKey, LogicalKeyboardKey, Modifiers,
};

use super::{CharacterActivator, LogicalKeySet, SingleActivator};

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
        return format!("{named:?}");
    }
    format!("{key:?}")
}

fn modifier_labels(modifiers: Modifiers, order: &[(Modifiers, &str)]) -> Vec<String> {
    order
        .iter()
        .filter_map(|&(modifier, label)| modifiers.contains(modifier).then(|| label.to_owned()))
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
