//! Edits build the next value directly, and selection changes do not copy
//! the text. Controller replacements follow the edit's caret policy, not
//! merely the directional remapping of a pure value replacement.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use incular_text::{TextEditingController, TextRange, TextSelection};

fn exactly_sized(controller: &TextEditingController) -> bool {
    controller.with_value(|value| value.text.capacity() == value.text.len())
}

#[test]
fn an_edit_leaves_the_text_exactly_sized() {
    let controller = TextEditingController::with_text("the quick brown fox".repeat(64));
    controller.set_selection(TextSelection::collapsed(40));
    controller.replace_selection("a");
    assert!(exactly_sized(&controller), "insertion");
    controller.backspace();
    assert!(exactly_sized(&controller), "backspace");
    controller.delete_forward();
    assert!(exactly_sized(&controller), "delete");
    controller.set_selection(TextSelection::new(10, 30));
    controller.replace_selection("replacement");
    assert!(exactly_sized(&controller), "replacement");
}

#[test]
fn edits_match_value_text_and_collapse_the_user_edit_caret() {
    let text = "ab\u{e9}\u{1F600}cd\nef";
    let selections = [
        TextSelection::collapsed(0),
        TextSelection::collapsed(text.len()),
        TextSelection::new(1, 4),
        // Reversed, and an edge inside a multi-byte character.
        TextSelection::new(9, 2),
        TextSelection::new(3, 6),
    ];
    for selection in selections {
        for replacement in ["", "x", "\u{4e16}\u{754c}", "two\nlines"] {
            let controller = TextEditingController::with_text(text);
            controller.set_selection(selection);
            let old = controller.value();
            let replaced = old.selection.range();
            // Flutter's EditableText paste collapses to the old selection
            // end before replacing, which places the caret after insertion.
            let expected = old
                .with_selection(TextSelection::collapsed(replaced.end))
                .replace(replaced, replacement);
            controller.replace_selection(replacement);
            assert_eq!(
                controller.value(),
                expected,
                "{selection:?} <- {replacement:?}"
            );
        }
    }
}

#[test]
fn deletion_matches_value_replacement_from_the_actual_selection() {
    let text = "a\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}b";
    for caret in [0, 1, text.len() - 1, text.len()] {
        let backspaced = TextEditingController::with_text(text);
        backspaced.set_selection(TextSelection::collapsed(caret));
        backspaced.backspace();
        let deleted = TextEditingController::with_text(text);
        deleted.set_selection(TextSelection::collapsed(caret));
        deleted.delete_forward();
        // One grapheme goes, whole, and the caret lands on its edge.
        for controller in [&backspaced, &deleted] {
            let value = controller.value();
            assert!(value.text.is_char_boundary(value.selection.extent));
            assert!(value.selection.is_collapsed());
            assert!(text.len() - value.text.len() <= text.len() - 2);
        }
    }
    let ranged = TextEditingController::with_text("hello world");
    ranged.set_selection(TextSelection::new(2, 7));
    let old = ranged.value();
    let deleted = old.selection.range();
    ranged.backspace();
    assert_eq!(ranged.value(), old.replace(deleted, ""));
    assert_eq!(ranged.selection(), TextSelection::collapsed(2));
}

#[test]
fn a_selection_change_notifies_once_and_only_when_it_changes() {
    let controller = TextEditingController::with_text("hello world");
    let seen = Rc::new(RefCell::new(Vec::new()));
    let log = seen.clone();
    let _token = controller.add_listener(move |value| log.borrow_mut().push(value.clone()));

    controller.set_selection(TextSelection::new(2, 5));
    assert_eq!(seen.borrow().len(), 1);
    assert_eq!(seen.borrow()[0].text, "hello world");
    assert_eq!(seen.borrow()[0].selection, TextSelection::new(2, 5));

    // The same selection again changes nothing.
    controller.set_selection(TextSelection::new(2, 5));
    assert_eq!(seen.borrow().len(), 1);

    // Out-of-range edges are clamped before the comparison.
    controller.set_selection(TextSelection::new(2, 500));
    assert_eq!(seen.borrow().len(), 2);
    assert_eq!(controller.selection(), TextSelection::new(2, 11));
    controller.set_selection(TextSelection::new(2, 900));
    assert_eq!(seen.borrow().len(), 2);

    controller.set_composing(Some(TextRange::new(1, 4)));
    assert_eq!(seen.borrow().len(), 3);
    assert_eq!(controller.composing(), Some(TextRange::new(1, 4)));
    controller.set_composing(Some(TextRange::new(1, 4)));
    assert_eq!(seen.borrow().len(), 3);
}

#[test]
fn a_selection_change_advances_only_the_visual_revision() {
    let controller = TextEditingController::with_text("hello");
    controller.set_preedit("pre", None);
    let (content, visual) = controller.revisions();
    controller.set_selection(TextSelection::collapsed(2));
    let (next_content, next_visual) = controller.revisions();
    assert_eq!(next_content, content);
    assert!(next_visual > visual);
    // As for every committed change, pending preedit text is dropped.
    assert_eq!(controller.preedit(), None);
}

/// Edit transforms are the input-formatter mechanism, and Flutter runs
/// formatters only when the text changes or a composition commits
/// (`_formatAndSetValue`, editable_text.dart). A selection-only change, from
/// a tap or a programmatic `selection =`, therefore skips them, while a user
/// edit still runs them.
#[test]
fn a_selection_change_skips_edit_transforms_but_an_edit_runs_them() {
    let controller = TextEditingController::with_text("hello world");
    let calls = Rc::new(Cell::new(0));
    let counted = calls.clone();
    let _transform = controller.register_edit_transform(move |_old, next| {
        counted.set(counted.get() + 1);
        next.clone()
    });
    controller.set_selection(TextSelection::collapsed(2));
    assert_eq!(calls.get(), 0);
    assert_eq!(controller.selection(), TextSelection::collapsed(2));
    controller.replace_selection("!");
    assert_eq!(calls.get(), 1);
    assert_eq!(controller.text(), "he!llo world");
}

#[test]
fn a_listener_may_edit_the_controller_it_observes() {
    let controller = TextEditingController::with_text("abc");
    let editor = controller.clone();
    let _token = controller.add_listener(move |value| {
        if value.selection.extent == 1 {
            editor.set_selection(TextSelection::collapsed(3));
        }
    });
    controller.set_selection(TextSelection::collapsed(1));
    assert_eq!(controller.selection(), TextSelection::collapsed(3));
}

#[test]
fn rope_edits_match_contiguous_controller_across_cluster_and_leaf_boundaries() {
    use incular_text::{TextBoundaryKind, TextEditingDelta};
    let initial = format!(
        "{}\r\n👩🏽‍💻क्ष🇨🇦a\u{301}{}",
        "a".repeat(4095),
        "\r\nதமிழ்\n".repeat(220)
    );
    let tree = TextEditingController::with_text(initial.clone());
    let flat = TextEditingController::with_text(initial.clone());
    let saved = tree.snapshot();
    for position in (-1..=1).chain(4090..4140).chain([initial.len() as isize]) {
        assert_eq!(
            saved.grapheme_at(position),
            TextBoundaryKind::Character.at(&initial, position)
        );
    }
    for i in 0..600 {
        let index = (i * 7919) % (flat.text_len() + 1);
        for editor in [&flat, &tree] {
            editor.set_selection(TextSelection::collapsed(index));
            match i % 8 {
                0 => editor.delete_backward(),
                1 => editor.delete_forward(),
                2 => editor.insert_text("👩🏽‍💻"),
                3 => editor.insert_text("\r\n"),
                4 => editor.move_left(false),
                5 => editor.move_right(true),
                6 => {
                    let at = editor.selection().extent;
                    editor.apply_delta(&TextEditingDelta::replace(TextRange::new(at, at), "🪴"));
                }
                _ => {
                    let at = editor.selection().extent;
                    editor
                        .replace_range_as_user_edit(TextRange::new(at, at), "é")
                        .unwrap();
                }
            }
        }
        assert_eq!(tree.snapshot().value(), flat.value());
        assert_eq!(tree.selected_text(), flat.selected_text());
        if i > 2 {
            assert!(!tree.has_flat_value());
        }
    }
    assert_eq!(saved.value().text, initial);
    tree.set_snapshot(saved);
    assert_eq!(tree.text(), initial);
}

#[test]
fn segmented_utf16_ranges_ime_and_formatter_notification_order() {
    use incular_text::{FlutterTextSelection, TextAffinity};
    let prefix = "😀\r\n".repeat(2048);
    let text = format!("{prefix}👩‍💻xyz{prefix}");
    let units = prefix.encode_utf16().count() as i64;
    let editor = TextEditingController::with_text(text.clone());
    let reference = TextEditingController::with_text(text);
    let _initial = editor.snapshot();
    editor.insert_text("x");
    reference.insert_text("x");
    for base in units - 4..units + 8 {
        for extent in units - 4..units + 8 {
            for affinity in [TextAffinity::Upstream, TextAffinity::Downstream] {
                let selection = FlutterTextSelection {
                    affinity,
                    ..FlutterTextSelection::new(base, extent)
                };
                for c in [&editor, &reference] {
                    assert!(c.set_flutter_selection_utf16(selection));
                }
                assert_eq!(editor.flutter_selection(), reference.flutter_selection());
                assert_eq!(
                    editor.selected_text_utf16(),
                    reference.selected_text_utf16()
                );
                assert_eq!(editor.selection(), reference.selection());
                assert!(!editor.has_flat_value());
            }
        }
    }
    editor.set_selection(TextSelection::collapsed(prefix.len()));
    editor.set_preedit("え", None);
    editor.commit_preedit("絵");
    assert_eq!(editor.preedit(), None);
    assert!(!editor.has_flat_value());
    let calls = Rc::new(RefCell::new(vec![]));
    let event = calls.clone();
    let _formatter = editor.register_edit_transform(move |before, after| {
        event.borrow_mut().push("format");
        if after.text.contains('!') {
            before.clone()
        } else {
            after.clone()
        }
    });
    let event = calls.clone();
    let _listener = editor.add_listener(move |_| event.borrow_mut().push("listen"));
    let event = calls.clone();
    let _observer = editor.observe(move |_| event.borrow_mut().push("observe"));
    let event = calls.clone();
    let _change = editor.observe_user_edits(move |_| event.borrow_mut().push("change"));
    let baseline = editor.snapshot();
    editor.insert_text("!");
    assert_eq!(editor.snapshot(), baseline);
    editor.insert_text("x");
    assert_eq!(
        &*calls.borrow(),
        &["format", "format", "listen", "observe", "change"]
    );
}

#[test]
fn caret_clamps_and_clears_composition_before_publishing_to_string_readers() {
    for persistent in [false, true] {
        let editor = TextEditingController::with_text("a😀bc");
        let saved = persistent.then(|| editor.snapshot());
        editor.set_selection(TextSelection::collapsed(5));
        editor.set_composing(Some(TextRange::new(1, 5)));
        // Exercise a materialized compatibility view alongside the root.
        editor.with_value(|v| assert_eq!(v.composing, Some(TextRange::new(1, 5))));
        let seen = Rc::new(RefCell::new(Vec::new()));
        let log = seen.clone();
        let _listener = editor.add_listener(move |v| {
            log.borrow_mut().push((v.selection, v.composing));
        });
        editor.move_cursor(3, true);
        editor.move_cursor(4, true);
        editor.move_cursor(usize::MAX, false);
        assert_eq!(
            *seen.borrow(),
            [
                (TextSelection::new(5, 1), Some(TextRange::new(1, 5))),
                (TextSelection::collapsed(7), None),
            ]
        );
        assert_eq!(editor.value().selection, TextSelection::collapsed(7));
        assert_eq!(editor.value().composing, None);
        if let Some(saved) = saved {
            assert_eq!(saved.value().text, "a😀bc");
        }
    }
}

#[test]
fn edits_keep_listener_order_and_values_when_a_callback_changes_registration() {
    let controller = TextEditingController::with_text("hello");
    let calls = Rc::new(RefCell::new(Vec::new()));
    let second = Rc::new(Cell::new(None));
    let added = Rc::new(Cell::new(None));
    let first = controller.add_listener({
        let controller = controller.clone();
        let calls = calls.clone();
        let second = second.clone();
        let added = added.clone();
        move |value| {
            let offset = value.selection.extent;
            calls.borrow_mut().push(("first", offset));
            if offset == 1 {
                assert!(controller.remove_listener(second.get().unwrap()));
                let calls = calls.clone();
                added.set(Some(controller.add_listener(move |value| {
                    calls.borrow_mut().push(("added", value.selection.extent));
                })));
                controller.set_selection(TextSelection::collapsed(2));
            }
        }
    });
    second.set(Some(controller.add_listener({
        let calls = calls.clone();
        move |value| calls.borrow_mut().push(("second", value.selection.extent))
    })));
    controller.set_selection(TextSelection::collapsed(1));
    assert_eq!(
        *calls.borrow(),
        [("first", 1), ("first", 2), ("added", 2), ("second", 1)],
    );
    assert!(!controller.remove_listener(second.get().unwrap()));
    assert!(controller.remove_listener(first));
    assert!(controller.remove_listener(added.get().unwrap()));
    controller.set_selection(TextSelection::collapsed(3));
    assert_eq!(calls.borrow().len(), 4);
}

#[test]
fn snapshot_arrows_do_not_copy_an_unwrapped_line() {
    use incular_tests::alloc::allocations_during;

    for text in ["x".repeat(65_536), "日本語".repeat(8_192)] {
        let editor = TextEditingController::with_text(text);
        let snapshot = editor.snapshot();
        // The middle of the input is also a storage boundary.
        for end in [editor.text_len(), editor.text_len() / 2] {
            editor.set_selection(TextSelection::collapsed(end));
            let calls = allocations_during(|| {
                editor.move_left(false);
                assert!(editor.selection().extent < end);
                assert_eq!(
                    snapshot.grapheme_at(end as isize - 1).0,
                    Some(editor.selection().extent)
                );
                editor.move_right(false);
                assert_eq!(editor.selection().extent, end);
            });
            assert_eq!(calls, 0);
        }
    }
}

#[test]
fn snapshot_graphemes_match_flat_text_across_a_leaf_seam() {
    use incular_text::TextBoundaryKind::Character;
    // The initial rope splits the 8192-byte input at byte 4096, rounded
    // down to a scalar boundary. A leaf edge need not be a grapheme edge.
    for (prefix, cluster) in [
        (4095, "\r\n"),
        (4095, "e\u{301}"),
        (4094, "\u{600}a"),
        (4090, "👩🏽‍💻"),
        (4090, "क्षि"),
        (4088, "🇨🇦🇦🇺🇫🇷"),
        (4020, &"🇨".repeat(80)),
        (4095, &format!("a{}", "\u{301}".repeat(80))),
    ] {
        let end = prefix + cluster.len();
        let text = format!(
            "{}{}{}",
            "x".repeat(prefix),
            cluster,
            "y".repeat(8192 - end)
        );
        let editor = TextEditingController::with_text(&text);
        let snapshot = editor.snapshot();
        for i in prefix - 1..=end + 1 {
            assert_eq!(
                snapshot.grapheme_at(i as isize),
                Character.at(&text, i as isize),
                "byte {i}, {cluster:?}"
            );
            editor.set_selection(TextSelection::collapsed(i));
            let start = editor.selection().extent;
            editor.move_left(false);
            assert_eq!(
                editor.selection().extent,
                Character.move_beyond(&text, start, false)
            );
            editor.set_selection(TextSelection::collapsed(start));
            editor.move_right(false);
            assert_eq!(
                editor.selection().extent,
                Character.move_beyond(&text, start, true)
            );
        }
    }
}
