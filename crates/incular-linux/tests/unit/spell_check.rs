use super::*;

#[test]
fn optional_dictionary_is_truthful_and_offsets_are_bytes() {
    let locale: Locale = "en-US".parse().unwrap();
    let text = "😀 hello wrng".to_owned();
    let Ok(result) = check(&locale, &[text.clone()], &|| false) else {
        // Distribution may omit Enchant or dictionaries entirely. A host
        // fixture that has both must not silently skip.
        assert!(std::env::var_os("INCULAR_REQUIRED_ENCHANT").is_none());
        return;
    };
    assert_eq!(result.len(), 1);
    assert!(
        result[0]
            .iter()
            .any(|s| text.get(s.range.clone()) == Some("wrng"))
    );
    assert!(
        result[0]
            .iter()
            .all(|s| text.is_char_boundary(s.range.start) && text.is_char_boundary(s.range.end))
    );
    assert!(check(&"qaa-Qaaa".parse().unwrap(), &[text.clone()], &|| false).is_err());
    // Repeated jobs must not unload GObject types and crash on re-entry.
    for _ in 0..3 {
        assert_eq!(check(&locale, &[text.clone()], &|| false).unwrap(), result);
    }
}
