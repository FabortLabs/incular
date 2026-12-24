//! Symbols that belong to no script find a system font on Windows.
#![cfg(target_os = "windows")]

use incular_text::{TextAlign, TextEngine, TextStyle};

#[test]
fn symbols_beside_latin_text_and_alone_have_a_glyph() {
    let mut engine = TextEngine::new();
    let mut missing = |text: &str| {
        engine
            .layout(text, &TextStyle::default(), None, TextAlign::Start)
            .lines
            .iter()
            .flat_map(|line| line.glyphs.iter())
            .any(|glyph| glyph.id == 0)
    };
    for text in ["⚙", "Settings ⚙", "Настройки ⚙", "✎", "⚠"] {
        assert!(!missing(text), "{text}");
    }
    // No font has a private use character of the last plane, so it shows
    // that a missing glyph is found.
    assert!(missing("\u{10F123}"));
}
