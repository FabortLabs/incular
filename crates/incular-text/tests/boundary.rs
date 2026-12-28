//! Flutter 3.41 `TextBoundary` behaviour (`services/text_boundary.dart` and
//! `WordBoundary.moveByWordBoundary` in `painting/text_painter.dart`).

use incular_text::TextBoundaryKind::{Character, Document, Paragraph, Word};

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn native_word_selection_finds_words_without_spaces() {
    for (text, expected) in [("ทุกสองสัปดาห์", "ทุก"), ("こんにちは世界", "こんにちは")]
    {
        assert_eq!(incular_text::word_boundary_at(text, 1), (0, expected.len()));
    }
}

/// Apple's and Android's segmenters count UTF-16 code units. After an emoji,
/// two units but four bytes, the Thai word's bounds stay UTF-8 offsets.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn native_word_selection_after_a_surrogate_pair_keeps_byte_offsets() {
    let text = "😀ทุกสองสัปดาห์";
    let start = "😀".len();
    assert_eq!(
        incular_text::word_boundary_at(text, start + 1),
        (start, start + "ทุก".len())
    );
}

#[test]
fn word_forward_stops_at_the_end_of_the_next_word() {
    // moveByWordBoundary skips the spaces between words: from the end of
    // "hello" the caret lands at the end of "world", not at its start.
    let text = "hello world";
    assert_eq!(Word.move_beyond(text, 0, true), 5);
    assert_eq!(Word.move_beyond(text, 5, true), 11);
    assert_eq!(Word.move_beyond(text, 11, true), 11, "already at the end");
}

#[test]
fn word_backward_stops_at_the_start_of_the_previous_word() {
    let text = "hello world";
    assert_eq!(Word.move_beyond(text, 11, false), 6);
    assert_eq!(Word.move_beyond(text, 6, false), 0);
    assert_eq!(Word.move_beyond(text, 0, false), 0, "already at the start");
}

#[test]
fn word_moves_skip_punctuation_runs() {
    let text = "foo, bar";
    assert_eq!(Word.move_beyond(text, 3, true), 8);
    assert_eq!(Word.move_beyond(text, 5, false), 0);
}

#[test]
fn word_moves_stop_at_newlines() {
    // WB3a/WB3b: hard breaks around newlines take precedence over the
    // space-skipping rule.
    let text = "ab\ncd";
    assert_eq!(Word.move_beyond(text, 0, true), 2);
    assert_eq!(Word.move_beyond(text, 2, true), 3);
}

#[test]
fn paragraph_boundaries_end_after_the_line_terminator() {
    let text = "ab\ncd\n";
    assert_eq!(Paragraph.trailing_at(text, 0), Some(3));
    assert_eq!(Paragraph.trailing_at(text, 3), Some(6));
    assert_eq!(Paragraph.trailing_at(text, 6), None);
    assert_eq!(Paragraph.leading_at("ab\ncd", 4), Some(3));
    assert_eq!(Paragraph.leading_at("ab\ncd", 1), Some(0));
    assert_eq!(
        Paragraph.trailing_at("a\r\nb", 0),
        Some(3),
        "CRLF is one terminator"
    );
}

#[test]
fn document_boundaries_span_the_whole_text() {
    assert_eq!(Document.leading_at("abc", 2), Some(0));
    assert_eq!(Document.trailing_at("abc", 1), Some(3));
    assert_eq!(Document.trailing_at("abc", 3), None);
    assert_eq!(Document.move_beyond("abc", 1, true), 3);
    assert_eq!(Document.move_beyond("abc", 2, false), 0);
}

#[test]
fn character_boundaries_follow_grapheme_clusters() {
    // "e" + combining acute accent, then "x".
    let text = "e\u{301}x";
    assert_eq!(Character.leading_at(text, 1), Some(0));
    assert_eq!(Character.trailing_at(text, 0), Some(3));
    assert_eq!(Character.move_beyond(text, 0, true), 3);
    assert_eq!(Character.move_beyond(text, 3, false), 0);
    assert_eq!(Character.trailing_at(text, 4), None);
}

#[test]
fn character_queries_match_full_segmentation_at_every_byte() {
    let segmenter = icu_segmenter::GraphemeClusterSegmenter::new();
    let flags = "🇦🇧".repeat(40);
    let accents = "\u{301}".repeat(80);
    for text in [
        "",
        "a",
        "字",
        "日本語字",
        "x\n🦀",
        "x\u{301}",
        "a\u{600}字",
        "x\r\n",
        "🇺🇸",
        "hello\r\nworld\r\r\n\n",
        "a\0b\t!#\u{fe0f}\u{20e3}1\u{20e3}2",
        "ab\u{600}cde\u{301}fg\r\nhi",
        "中文前缀👩🏽‍💻क्ष\u{200d}ण각한글",
        "ab\u{600}x\u{301}y\u{200d}z\0a",
        &format!("ab🇨{flags}🇩尾"),
        &format!("ab{accents}z"),
    ] {
        let breaks: Vec<_> = segmenter.segment_str(text).collect();
        for byte in 0..=text.len() + 1 {
            let position = byte as isize;
            let offset = text.floor_char_boundary(byte);
            let leading = breaks.iter().copied().rfind(|&b| b <= offset);
            let trailing = breaks.iter().copied().find(|&b| b > offset);
            let previous = breaks.iter().copied().rfind(|&b| b < offset);
            assert_eq!(
                Character.at(text, position),
                (leading, trailing),
                "byte {byte} in {text:?}"
            );
            assert_eq!(Character.leading_at(text, position), leading);
            assert_eq!(Character.trailing_at(text, position), trailing);
            assert_eq!(
                Character.move_beyond(text, byte, false),
                previous.unwrap_or(0)
            );
            assert_eq!(
                Character.move_beyond(text, byte, true),
                trailing.unwrap_or(text.len())
            );
        }
    }
}

#[test]
fn caret_and_deletion_agree_on_a_joined_emoji_after_a_long_prefix() {
    use incular_text::{TextEditingController, TextSelection};

    let prefix = "日本語の入力".repeat(500);
    let emoji = "👩🏽‍💻";
    let controller = TextEditingController::with_text(format!("{prefix}{emoji}!"));
    let start = prefix.len();
    let end = start + emoji.len();
    controller.move_cursor(start, false);
    controller.move_right(true);
    assert_eq!(controller.selection(), TextSelection::new(start, end));
    controller.move_left(false);
    assert_eq!(controller.selection(), TextSelection::collapsed(start));
    controller.delete_forward();
    assert_eq!(controller.text(), format!("{prefix}!"));
    controller.insert_text(emoji);
    controller.backspace();
    assert_eq!(controller.text(), format!("{prefix}!"));
    assert_eq!(controller.selection(), TextSelection::collapsed(start));
}

#[test]
fn a_host_word_segmenter_replaces_the_built_in_one() {
    // A host segmenting "東京都" as "東京" + "都", as a browser dictionary does.
    let text = "東京都";
    incular_text::set_word_segmenter(|text| (text == "東京都").then(|| vec![0, 6, 9]));
    assert_eq!(Word.move_beyond(text, 0, true), 6);
    assert_eq!(Word.move_beyond(text, 9, false), 6);
    // Declining a text falls back to the built-in segmenter.
    assert_eq!(Word.move_beyond("hello world", 0, true), 5);
}

#[test]
fn moving_over_separators_preserves_host_calls_even_when_the_host_declines() {
    use std::cell::Cell;
    use std::rc::Rc;

    // On the second lookup, the host splits "ab" into separate words.
    // Reusing the first (fallback) result would incorrectly jump to 4.
    let calls = Rc::new(Cell::new(0));
    let count = Rc::clone(&calls);
    incular_text::set_word_segmenter(move |text| {
        if text != "x!ab" {
            return None;
        }
        count.set(count.get() + 1);
        (count.get() == 2).then(|| vec![0, 1, 2, 3, 4])
    });
    assert_eq!(Word.move_beyond("x!ab", 1, true), 3);
    assert_eq!(calls.get(), 2);
    assert_eq!(Word.move_beyond("x!ab", 2, false), 0);
    assert_eq!(calls.get(), 4);
    assert_eq!(Word.at("x!ab", 4), (Some(4), Some(4)));
    assert_eq!(calls.get(), 6);
}

#[test]
fn long_ascii_word_queries_do_not_allocate_a_break_table() {
    use incular_tests::alloc::allocations_during;
    use incular_text::{accessibility_word_cursor, word_boundary_at};

    let prefix = "alpha beta ".repeat(2_000);
    let text = format!("{prefix}ab{}cd", "!".repeat(64));
    let middle = prefix.len() + 34;
    let query = || {
        assert_eq!(word_boundary_at(&text, 2), (0, 5));
        assert_eq!(Word.move_beyond(&text, middle, false), prefix.len());
        assert_eq!(Word.move_beyond(&text, middle, true), text.len());
        assert_eq!(accessibility_word_cursor(&text, 0, true), Some(6));
        assert_eq!(accessibility_word_cursor(&text, 6, false), Some(0));
    };
    query();
    assert_eq!(allocations_during(query), 0);
}

#[test]
fn assistive_word_moves_skip_only_layout_whitespace_and_clamp_multibyte_offsets() {
    use incular_text::accessibility_word_cursor as cursor;

    let text = "é  !\n😄\tA";
    let emoji = text.find('😄').unwrap();
    let last = text.len() - 1;
    assert_eq!(cursor(text, 1, false), None);
    assert_eq!(cursor(text, 1, true), Some(4));
    assert_eq!(cursor(text, 4, true), Some(emoji));
    assert_eq!(cursor(text, emoji + 2, false), Some(4));
    assert_eq!(cursor(text, emoji + 2, true), Some(last));
    assert_eq!(cursor(text, usize::MAX, false), Some(last));
    assert_eq!(cursor(text, usize::MAX, true), None);
    assert_eq!(cursor("", 0, false), None);
    assert_eq!(cursor("", 0, true), None);
}

#[test]
fn word_queries_keep_global_offsets_across_restart_and_batch_edges() {
    use incular_text::{accessibility_word_cursor, word_boundary_at};

    let prefix = "א\u{301} 🇦🇧😺 first ".repeat(8);
    let first = prefix.len() - "first ".len();
    let second = prefix.len();
    for count in [0, 30, 31, 32, 33, 61, 62, 63, 254, 256, 258] {
        let text = format!("{prefix}second{} end", "!".repeat(count));
        let end = text.len() - 3;
        assert_eq!(word_boundary_at(&text, second + 1), (second, second + 6));
        assert_eq!(word_boundary_at(&text, end), (end, text.len()));
        assert_eq!(accessibility_word_cursor(&text, second, false), Some(first));
        assert_eq!(Word.move_beyond(&text, second + 6, true), text.len());
        assert_eq!(Word.move_beyond(&text, end, false), second);
        let previous = if count == 0 { second } else { end - 2 };
        assert_eq!(accessibility_word_cursor(&text, end, false), Some(previous));
    }
}
