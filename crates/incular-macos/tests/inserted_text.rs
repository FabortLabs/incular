//! Text that AppKit inserts is delivered once: by Winit, or else by
//! `incular-macos`.

#[path = "../src/inserted_text.rs"]
mod inserted_text;

use inserted_text::Insertion;

fn insertion(text: &str) -> Insertion {
    Insertion {
        text: text.to_owned(),
        during_key_press: false,
        ends_composition: false,
        replaces_text: false,
    }
}

#[test]
fn text_from_the_emoji_viewer_or_dictation_is_dropped_by_winit() {
    for text in ["👩‍👩‍👧", "Hello there.", "one\ntwo"] {
        assert_eq!(insertion(text).dropped_text().as_deref(), Some(text));
    }
}

#[test]
fn text_that_winit_reports_is_not_delivered_twice() {
    let key = Insertion {
        during_key_press: true,
        ..insertion("a")
    };
    assert_eq!(key.dropped_text(), None);
    let composed = Insertion {
        ends_composition: true,
        ..insertion("漢字")
    };
    assert_eq!(composed.dropped_text(), None);
}

#[test]
fn commands_and_replacements_are_not_inserted() {
    for text in ["", "\r", "\u{8}"] {
        assert_eq!(insertion(text).dropped_text(), None);
    }
    // The accent picked for a held key would follow the letter it replaces.
    let accent = Insertion {
        replaces_text: true,
        ..insertion("é")
    };
    assert_eq!(accent.dropped_text(), None);
}
