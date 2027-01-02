use incular_platform::{TextInputReplacement, TextInputState, exact_utf16_byte_offset};

fn replacement() -> TextInputReplacement {
    TextInputReplacement {
        expected: TextInputState {
            text: "before🙂after".into(),
            selection_start: 6,
            selection_end: 10,
            composing: Some((6, 10)),
        },
        range: (6, 8),
        text: "🦀\0".into(),
        selection: (9, 9),
        composing: None,
    }
}

#[test]
fn exact_replacement_and_selection_have_different_coordinate_spaces() {
    let edit = replacement();
    let next = edit.apply().unwrap();
    assert_eq!(&*next.text, "before🦀\0after");
    assert_eq!((next.selection_start, next.selection_end), (11, 11));
    assert_eq!(next.composing, None);
    assert_eq!(exact_utf16_byte_offset("🙂", 0), Some(0));
    assert_eq!(exact_utf16_byte_offset("🙂", 1), None);
    assert_eq!(exact_utf16_byte_offset("🙂", 2), Some(4));
    assert_eq!(exact_utf16_byte_offset("🙂", 3), None);
    let diagnostic = format!("{edit:?}");
    assert!(!diagnostic.contains("before"));
    assert!(!diagnostic.contains("🦀"));
}

#[test]
fn invalid_range_result_and_snapshot_are_rejected_without_rounding() {
    let mut edit = replacement();
    edit.range = (7, 8);
    assert!(edit.apply().is_none());
    edit = replacement();
    edit.selection = (7, 7);
    assert!(edit.apply().is_none());
    edit = replacement();
    edit.composing = Some((9, 8));
    assert!(edit.apply().is_none());
    edit = replacement();
    edit.expected.selection_start = usize::MAX;
    assert!(edit.apply().is_none());
    edit = replacement();
    edit.range = (8, 6);
    assert!(edit.apply().is_none());
}
