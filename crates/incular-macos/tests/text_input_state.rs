#[path = "../src/text_input_state.rs"]
mod adapter;
use adapter::*;
use incular_platform::{TextInputState, TextInputConfiguration, TextInputType, TextInputClientId, TextInputAction, TextInputTraits};

fn state(
    text: &str,
    selection: (usize, usize),
    composing: Option<(usize, usize)>,
) -> TextInputState {
    TextInputState {
        text: text.into(),
        selection_start: selection.0,
        selection_end: selection.1,
        composing,
    }
}

#[test]
fn emoji_selection_and_replacement_use_document_utf16_not_utf8() {
    let initial = state("A🙂hé", (5, 1), None);
    assert_eq!(selection(&initial), Some((1, 3)));
    assert_eq!(substring(&initial, 1, 2), Some(("🙂", (1, 3))));
    assert_eq!(substring(&initial, 2, 1), None);
    let (_, next) = edit(&initial, None, "🦀".into(), None).unwrap();
    assert_eq!(&*next.text, "A🦀hé");
    assert_eq!((next.selection_start, next.selection_end), (5, 5));
    let (_, next) = edit(&next, Some((3, 5)), "llo".into(), None).unwrap();
    assert_eq!(&*next.text, "A🦀llo");
    assert_eq!(next.selection_end, 8);
}

#[test]
fn marked_updates_use_relative_selection_then_commit_entire_mark() {
    let initial = state("ab cd", (2, 2), None);
    let (_, marked_value) = edit(&initial, None, "に🙂".into(), Some((1, 1))).unwrap();
    assert_eq!(marked(&marked_value), Some((2, 5)));
    assert_eq!(selection(&marked_value), Some((3, 3)));
    let (_, next) = edit(&marked_value, None, "日本".into(), Some((2, 2))).unwrap();
    assert_eq!(&*next.text, "ab日本 cd");
    assert_eq!(marked(&next), Some((2, 4)));
    let (_, committed) = edit(&next, None, "日本語".into(), None).unwrap();
    assert_eq!(&*committed.text, "ab日本語 cd");
    assert_eq!(committed.composing, None);
    assert_eq!(selection(&committed), Some((5, 5)));
}

#[test]
fn unmark_finishes_without_reinserting_or_moving_selection() {
    let initial = state("a🙂b", (5, 1), Some((1, 5)));
    let (_, next) = unmark(&initial).unwrap();
    assert_eq!(next.text, initial.text);
    assert_eq!((next.selection_start, next.selection_end), (5, 1));
    assert!(next.composing.is_none());
    assert!(unmark(&next).is_none());
}

#[test]
fn malformed_ranges_never_round_surrogate_halves_or_overflow() {
    let initial = state("A🙂b", (1, 1), None);
    for range in [(2, 3), (3, 2), (0, usize::MAX)] {
        assert!(edit(&initial, Some(range), "x".into(), None).is_none());
    }
    assert!(edit(&initial, None, "🙂".into(), Some((1, 1))).is_none());
    let (_, next) = edit(&initial, None, "é".into(), Some((200, 300))).unwrap();
    assert_eq!(selection(&next), Some((2, 2)));
}

#[test]
fn ordinary_keys_forward_only_once_explicit_edits_and_marks_are_consumed() {
    assert!(forward_plain_key(Some("x"), "x", false, false));
    assert!(!forward_plain_key(Some("x"), "x", true, false));
    assert!(!forward_plain_key(Some("x"), "x", false, true));
    assert!(!forward_plain_key(Some("x"), "🙂", false, false));
    assert!(!forward_plain_key(None, "dictation", false, false));
}

#[test]
fn substring_is_bounded_and_never_splits_unicode() {
    let long = "🙂".repeat(40_000);
    let initial = state(&long, (0, 0), None);
    assert_eq!(substring(&initial, 0, usize::MAX).unwrap().1, (0, 65_536));
    assert_eq!(substring(&initial, 0, 1), Some(("", (0, 0))));
}

#[test]
fn consumed_native_key_never_also_reaches_winit_and_candidate_navigation_stays_native() {
    assert!(!KeyOutput { edited: true, plain: true, command: true }.forward(true, true, true));
    assert!(KeyOutput { plain: true, ..Default::default() }.forward(true, false, false));
    assert!(KeyOutput { command: true, ..Default::default() }.forward(true, true, false));
    assert!(!KeyOutput::default().forward(true, true, false));
    assert!(!KeyOutput::default().forward(true, false, false));
    assert!(KeyOutput::default().forward(true, false, true));
    assert!(KeyOutput::default().forward(false, false, false));
}

#[test]
fn private_disabled_and_read_only_clients_never_supply_surrounding_text() {
    let mut config = TextInputConfiguration {
        client: TextInputClientId::new(1),
        input_type: TextInputType::Text,
        action: TextInputAction::Done,
        multiline: false,
        enabled: true,
        read_only: false,
        obscure_text: false,
        traits: TextInputTraits::default(),
    };
    assert!(supports_document_input(&config));
    config.obscure_text = true;
    assert!(!supports_document_input(&config));
    config.obscure_text = false;
    config.input_type = TextInputType::Password;
    assert!(!supports_document_input(&config));
    config.input_type = TextInputType::NumberPassword { signed: false, decimal: false };
    assert!(!supports_document_input(&config));
    config.input_type = TextInputType::Text;
    config.traits.enable_ime_personalized_learning = false;
    assert!(!supports_document_input(&config));
    config.traits.enable_ime_personalized_learning = true;
    config.read_only = true;
    assert!(!supports_document_input(&config));
    config.read_only = false;
    config.enabled = false;
    assert!(!supports_document_input(&config));
}

#[test]
fn native_mark_is_retired_when_corrected_but_not_on_selection_only_change() {
    let previous = state("a🙂b", (1, 1), Some((1, 5)));
    let selection_only = state("a🙂b", (5, 5), Some((1, 5)));
    assert!(!invalidates_mark(&previous, &selection_only));
    assert!(invalidates_mark(&previous, &state("ab", (1, 1), None)));
    assert!(invalidates_mark(&previous, &state("a🙂b", (5, 5), None)));
    assert!(!invalidates_mark(&state("ab", (1, 1), None), &previous));
}

#[test]
fn private_editor_allows_only_direct_unmarked_insertions_without_an_explicit_range() {
    assert!(private_insertion_allowed(false, false, true));
    assert!(!private_insertion_allowed(true, false, true));
    assert!(!private_insertion_allowed(false, true, true));
    assert!(!private_insertion_allowed(false, false, false));
}

#[test]
fn direct_text_is_not_a_control_command_and_long_press_replaces_the_letter() {
    // Preserve the useful #318 emoji/dictation/ordinary-command cases.
    for text in ["👩‍👩‍👧", "Hello there.", "one\ntwo"] {
        assert!(direct_plain_text(text));
        let (_, next) = edit(&state("", (0, 0), None), None, text.into(), None).unwrap();
        assert_eq!(&*next.text, text);
    }
    for command in ["", "\r", "\u{8}"] {
        assert!(!direct_plain_text(command));
    }
    let (_, next) = edit(&state("teh", (2, 2), None), Some((1, 2)), "é".into(), None).unwrap();
    assert_eq!(&*next.text, "téh");
}


#[test]
fn inherited_ime_callbacks_stop_after_hide_clear_focus_loss_and_reset() {
    // The original Winit setMarkedText queues preedit even with ime_allowed
    // disabled. Only the live, shown private connection may reach it.
    let private = Some((true, true));
    assert!(forward_private_ime(true, false, private));
    assert!(!forward_private_ime(true, false, Some((false, true))));
    assert!(!forward_private_ime(true, false, None));
    assert!(!forward_private_ime(false, false, private));
    assert!(!forward_private_ime(true, true, private));
    assert!(!forward_private_ime(true, false, Some((true, false))));
    // A newly opened private client can still compose through Winit.
    assert!(forward_private_ime(true, false, private));
}
