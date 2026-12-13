#![cfg(debug_assertions)]

use incular_core::{DiagnosticLevel, DiagnosticsNode, KeyboardKey, Modifiers};
use incular_gestures::{CharacterActivator, LogicalKeySet, SingleActivator};

fn key(text: &str) -> KeyboardKey {
    KeyboardKey::Character(text.into())
}

fn text(properties: Vec<DiagnosticsNode>) -> Vec<String> {
    properties
        .into_iter()
        .map(|node| node.to_string_deep(DiagnosticLevel::Info).trim().into())
        .collect()
}

#[test]
fn a_logical_key_set_reports_one_canonical_keys_property() {
    let set = LogicalKeySet::new([key("b"), key("a"), key("b")]);
    assert_eq!(text(set.debug_properties()), ["keys: Key A + Key B"]);
}

#[test]
fn a_single_activator_reports_just_the_key_by_default() {
    assert_eq!(
        text(SingleActivator::new(key("a"), Modifiers::empty()).debug_properties()),
        ["keys: Key A"]
    );
}

#[test]
fn a_single_activator_reports_when_repeats_are_excluded() {
    let a = SingleActivator::new(key("a"), Modifiers::empty()).with_repeats(false);
    assert_eq!(
        text(a.debug_properties()),
        ["keys: Key A", "excluding repeats"]
    );
}

#[test]
fn a_single_activator_reports_modifiers_in_flutter_order() {
    let a = SingleActivator::new(
        key("a"),
        Modifiers::SHIFT | Modifiers::META | Modifiers::ALT | Modifiers::CONTROL,
    );
    assert_eq!(
        text(a.debug_properties()),
        ["keys: Control + Alt + Meta + Shift + Key A"]
    );
}

#[test]
fn a_character_activator_reports_the_produced_character_verbatim() {
    assert_eq!(
        text(CharacterActivator::new("A").debug_properties()),
        ["character: 'A'"]
    );
}

#[test]
fn a_character_activator_reports_when_repeats_are_excluded() {
    let a = CharacterActivator::new("A").include_repeats(false);
    assert_eq!(
        text(a.debug_properties()),
        ["character: 'A'", "excluding repeats"]
    );
}

#[test]
fn a_character_activator_reports_modifiers_ahead_of_the_character() {
    let a = CharacterActivator::new("A").meta(true).control(true);
    assert_eq!(
        text(a.debug_properties()),
        ["character: Control + Meta + 'A'"]
    );
    let all = a.alt(true);
    assert_eq!(
        text(all.debug_properties()),
        ["character: Alt + Control + Meta + 'A'"]
    );
}
