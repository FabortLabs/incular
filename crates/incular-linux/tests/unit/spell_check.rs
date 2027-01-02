use super::*;

#[test]
fn optional_dictionary_is_truthful_and_offsets_are_bytes() {
    let locale: Locale = "en-US".parse().unwrap();
    let text = "😀 hello wrng".to_owned();
    let collect = |locale: &Locale| {
        let mut result = Vec::new();
        check(
            locale,
            std::slice::from_ref(&text),
            &|| false,
            &mut |_, spans| result.push(spans),
        )?;
        Ok::<_, PlatformOperationError>(result)
    };
    let Ok(result) = collect(&locale) else {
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
    assert!(collect(&"qaa-Qaaa".parse().unwrap()).is_err());
    assert!(result[0].iter().all(|span| span.suggestions.is_empty()));
    let wrong = result[0]
        .iter()
        .find(|span| text.get(span.range.clone()) == Some("wrng"))
        .unwrap();
    assert!(
        !suggest(&locale, &text, wrong.range.clone(), &|| false)
            .unwrap()
            .is_empty()
    );
    // Repeated jobs must not unload GObject types and crash on re-entry.
    for _ in 0..3 {
        assert_eq!(collect(&locale).unwrap(), result);
    }
}
