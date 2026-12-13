#![cfg(debug_assertions)]

use std::rc::Rc;

use incular_core::{DiagnosticLevel, KeyboardKey, NamedKey};
use incular_widgets::{
    ActivateIntent, DirectionalFocusIntent, LogicalKeySet, ShortcutManager, ShortcutScope,
    Shortcuts, SizedBox, TraversalDirection,
};

fn key(text: &str) -> KeyboardKey {
    KeyboardKey::Character(text.into())
}

fn normalized(text: &str) -> String {
    let mut normalized = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        normalized.push(ch);
        if ch == '#' {
            for _ in 0..5 {
                assert!(chars.next().is_some_and(|id| id.is_ascii_hexdigit()));
                normalized.push('0');
            }
        }
    }
    normalized.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn properties(scope: &ShortcutScope) -> Vec<String> {
    scope
        .debug_properties()
        .into_iter()
        .map(|node| normalized(&node.to_string_deep(DiagnosticLevel::Info)))
        .collect()
}

fn plain(keys: LogicalKeySet) -> Shortcuts<ActivateIntent> {
    let mut shortcuts = Shortcuts::typed();
    shortcuts.bind_key_set(keys, ActivateIntent);
    shortcuts
}

#[test]
fn a_shortcuts_scope_describes_different_intent_types_and_direction() {
    let shift = KeyboardKey::Named(NamedKey::Shift);
    let activation = plain(LogicalKeySet::new([shift.clone(), key("a")]));
    let mut directional = Shortcuts::<DirectionalFocusIntent>::typed();
    directional.bind_key_set(
        LogicalKeySet::new([shift, KeyboardKey::Named(NamedKey::ArrowRight)]),
        DirectionalFocusIntent::new(TraversalDirection::Right),
    );
    let scope = ShortcutScope::combine(
        Rc::new(activation),
        Rc::new(directional),
        SizedBox::shrink(),
    );
    assert_eq!(
        properties(&scope),
        [
            "shortcuts: {{Shift + Key A}: ActivateIntent#00000, {Shift + Arrow Right}: DirectionalFocusIntent#00000(direction: right)}",
        ]
    );
}

#[test]
fn a_shortcuts_debug_label_replaces_the_map_description() {
    let scope = ShortcutScope::new(
        Rc::new(plain(LogicalKeySet::new([key("a"), key("b")]))),
        SizedBox::shrink(),
    )
    .debug_label("<Debug Label>");
    assert_eq!(properties(&scope), ["shortcuts: <Debug Label>"]);
}

#[test]
fn an_unmanaged_scope_reports_the_map_without_a_manager_property() {
    let scope = ShortcutScope::new(
        Rc::new(plain(LogicalKeySet::new([key("a"), key("b")]))),
        SizedBox::shrink(),
    );
    assert_eq!(
        properties(&scope),
        ["shortcuts: {{Key A + Key B}: ActivateIntent#00000}"]
    );
}

#[test]
fn a_managed_scope_reports_its_manager_and_the_current_effective_map() {
    let manager = ShortcutManager::with_shortcuts(plain(LogicalKeySet::new([key("a"), key("b")])));
    let scope = ShortcutScope::manager(manager.clone(), SizedBox::shrink());
    assert_eq!(
        properties(&scope),
        [
            "manager: ShortcutManager#00000(shortcuts: {LogicalKeySet#00000(keys: Key A + Key B): ActivateIntent#00000})",
            "shortcuts: {{Key A + Key B}: ActivateIntent#00000}",
        ]
    );
    manager.set_shortcuts(plain(LogicalKeySet::new([key("c")])));
    assert_eq!(
        properties(&scope),
        [
            "manager: ShortcutManager#00000(shortcuts: {LogicalKeySet#00000(keys: Key C): ActivateIntent#00000})",
            "shortcuts: {{Key C}: ActivateIntent#00000}",
        ]
    );
}
