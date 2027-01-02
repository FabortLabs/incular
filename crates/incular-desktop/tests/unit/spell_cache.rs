use super::*;

#[test]
fn utf16_offsets_are_exact() {
    let text = "a😀ébc";
    assert_eq!(utf16_range(text, 1, 2), Some(1..5));
    assert_eq!(utf16_range(text, 2, 1), None);
    assert_eq!(utf16_range(text, 3, 1), Some(5..7));
    assert_eq!(utf16_range(text, 4, 2), Some(7..9));
    assert_eq!(utf16_range(text, usize::MAX, 1), None);
    assert_eq!(utf16_range(text, 1, 0), None);
}
#[test]
fn paragraph_reuse_rebases_non_ascii_and_repeated_text() {
    let l: Locale = "en-US".parse().unwrap();
    let mut state = Cache::default();
    let initial = "é\nwrng\nwrng\n";
    assert_eq!(changes(&mut state, &l, initial), ["é\n", "wrng\n"]);
    state.paragraphs.insert("é\n".into(), Vec::new());
    state
        .paragraphs
        .insert("wrng\n".into(), vec![SuggestionSpan::new(0..4, ["wrong"])]);
    let moved = "😀\nwrng\nwrng\n";
    assert_eq!(changes(&mut state, &l, moved), ["😀\n"]);
    assert_eq!(
        combine(&state, &l, moved)
            .iter()
            .map(|span| span.range.clone())
            .collect::<Vec<_>>(),
        [5..9, 10..14]
    );
    state
        .ignored
        .entry(l.clone())
        .or_default()
        .insert("wrng".into());
    assert!(combine(&state, &l, moved).is_empty());
    assert_eq!(changes(&mut state, &"fr".parse().unwrap(), moved).len(), 2);
}
#[test]
fn invalid_ranges_not_exposed() {
    let l: Locale = "en-US".parse().unwrap();
    let mut state = Cache::default();
    state.paragraphs.insert(
        "é\n".into(),
        vec![
            SuggestionSpan::new(1..2, ["bad"]),
            SuggestionSpan::new(0..2, ["good"]),
        ],
    );
    let spans = combine(&state, &l, "é\n");
    assert_eq!(spans.len(), 1);
    assert_eq!(spans[0].suggestions, ["good"]);
}

#[test]
fn long_document_rechecks_only_the_edited_paragraph_each_time() {
    let locale: Locale = "en-US".parse().unwrap();
    let mut state = Cache::default();
    let mut paragraphs: Vec<_> = (0..1000).map(|i| format!("paragraph {i}\n")).collect();
    let first = changes(&mut state, &locale, &paragraphs.concat());
    assert_eq!(first.len(), 1000);
    state
        .paragraphs
        .extend(first.into_iter().map(|part| (part, Vec::new())));
    let mut changed = 0;
    for edit in 0..10 {
        paragraphs[edit * 71] = format!("edited {edit}\n");
        let missing = changes(&mut state, &locale, &paragraphs.concat());
        assert_eq!(missing.len(), 1);
        changed += missing.len();
        state
            .paragraphs
            .extend(missing.into_iter().map(|part| (part, Vec::new())));
    }
    assert_eq!(changed, 10);
    assert_eq!(state.paragraphs.len(), 1000);
}
