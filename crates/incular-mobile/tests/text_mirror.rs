//! The edits iOS's keyboard makes, as Flutter's `FlutterTextInputView` applies
//! them.

use incular_mobile::text_mirror::{MirrorChange, TextMirror};
use incular_platform::TextInputState;

fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn mirror(text: &str, start: usize, end: usize) -> TextMirror {
    let mut mirror = TextMirror::default();
    mirror.set_state(&TextInputState {
        text: text.into(),
        selection_start: start,
        selection_end: end,
        composing: None,
    });
    mirror
}

fn at_end(text: &str) -> TextMirror {
    mirror(text, text.len(), text.len())
}

#[test]
fn typing_replaces_the_selection_and_reports_utf8_offsets() {
    let mut mirror = mirror("héllo", 1, 3);
    mirror.insert(&units("日本"));
    let state = mirror.state();
    assert_eq!(&*state.text, "h日本llo");
    assert_eq!((state.selection_start, state.selection_end), (7, 7));
    assert_eq!(state.composing, None);
}

#[test]
fn a_backwards_selection_is_taken_in_order() {
    assert_eq!(mirror("abcd", 3, 1).selection(), 1..3);
}

#[test]
fn only_real_changes_are_reported_to_the_input_method() {
    let mut mirror = at_end("ab");
    let same = mirror.state();
    assert_eq!(mirror.set_state(&same), MirrorChange::default());
    let moved = TextInputState {
        selection_start: 0,
        selection_end: 0,
        ..same
    };
    assert_eq!(
        mirror.set_state(&moved),
        MirrorChange {
            text: false,
            selection: true
        }
    );
}

#[test]
fn backspace_deletes_a_whole_emoji_but_one_mark_of_other_characters() {
    for (text, left) in [
        ("ab", "a"),
        ("a👨‍👩‍👧‍👦", "a"),
        ("a👍🏽", "a"),
        ("a🇫🇷", "a"),
        ("a1\u{fe0f}\u{20e3}", "a"),
        // Thai deletes the vowel sign and keeps the consonant.
        ("กี", "ก"),
        ("e\u{301}", "e"),
        // Not an emoji, but half of it would not be text.
        ("a𝒳", "a"),
    ] {
        let mut mirror = at_end(text);
        assert!(mirror.delete_backward());
        assert_eq!(&*mirror.state().text, left, "after deleting from {text:?}");
        assert_eq!(mirror.state().selection_start, left.len());
    }
}

#[test]
fn backspace_at_the_start_does_nothing() {
    assert!(!mirror("ab", 0, 0).delete_backward());
    assert!(!TextMirror::default().delete_backward());
}

#[test]
fn half_an_emoji_after_a_delete_brings_the_emoji_back() {
    let mut mirror = at_end("a😀");
    mirror.delete_backward();
    let first = units("😀")[0];
    mirror.insert(&[first]);
    assert_eq!(&*mirror.state().text, "a😀");

    mirror.delete_backward();
    mirror.begin_edit();
    mirror.insert(&[first]);
    assert_eq!(&*mirror.state().text, "a\u{fffd}");
}

#[test]
fn composing_replaces_the_composing_text_until_it_is_accepted() {
    let mut mirror = at_end("a");
    mirror.set_marked(&units("ni"), 2..2);
    mirror.set_marked(&units("你"), 0..1);
    let state = mirror.state();
    assert_eq!(&*state.text, "a你");
    assert_eq!(state.composing, Some((1, 4)));
    assert_eq!((state.selection_start, state.selection_end), (1, 4));

    assert!(mirror.unmark());
    assert!(!mirror.unmark());
    assert_eq!(&*mirror.state().text, "a你");
}

#[test]
fn accepted_text_replaces_all_of_the_composing_text() {
    let mut mirror = at_end("a");
    mirror.set_marked(&units("nihao"), 1..2);
    mirror.insert(&units("你好"));
    assert_eq!(&*mirror.state().text, "a你好");
    assert_eq!(mirror.marked(), None);
}

#[test]
fn clearing_the_composing_text_ends_composition() {
    let mut mirror = at_end("a");
    mirror.set_marked(&units("n"), 1..1);
    mirror.set_marked(&[], 0..0);
    assert_eq!(mirror.marked(), None);
    assert_eq!(&*mirror.state().text, "a");
}

#[test]
fn ranges_past_the_text_are_cut() {
    let mut mirror = at_end("abc");
    assert_eq!(mirror.text_in(2..9), "c");
    assert_eq!(mirror.text_in(7..9), "");
    mirror.replace(2..9, &units("z"));
    assert_eq!(&*mirror.state().text, "abz");
    mirror.set_selection(1..40);
    assert_eq!(mirror.selection(), 1..3);
}

#[test]
fn a_selection_never_starts_inside_a_character() {
    let mut mirror = at_end("a😀b");
    mirror.set_selection(2..2);
    assert_eq!(mirror.selection(), 1..1);
}

#[test]
fn positions_step_over_whole_characters() {
    // One code unit, then eleven for the family, then one.
    let mirror = at_end("a👨‍👩‍👧‍👦b");
    assert_eq!(mirror.len(), 13);
    assert_eq!(mirror.offset(0, 1), Some(1));
    assert_eq!(mirror.offset(0, 2), Some(12));
    assert_eq!(mirror.offset(13, -2), Some(1));
    assert_eq!(mirror.offset(12, 2), None);
    assert_eq!(mirror.offset(0, -1), None);
    assert_eq!(mirror.offset(13, 0), Some(13));
    assert_eq!(mirror.character_at(5), 1..12);
    assert_eq!(mirror.character_at(13), 13..13);
}

#[test]
fn characters_and_lines_do_not_cross_a_line_break() {
    let mirror = at_end("ab\n\nc😀");
    assert_eq!(mirror.line_at(1), 0..2);
    assert_eq!(mirror.line_at(2), 0..2);
    assert_eq!(mirror.line_at(3), 3..3);
    assert_eq!(mirror.line_at(5), 4..7);
    assert_eq!(mirror.character_at(2), 2..3);
    assert_eq!(mirror.character_at(3), 3..4);
    assert_eq!(mirror.character_at(6), 5..7);
}
