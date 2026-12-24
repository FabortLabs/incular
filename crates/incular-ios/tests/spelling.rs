//! Languages and word ranges for iOS's spell checker.

use incular_config::Locale;
use incular_ios::spelling::{checker_language, misspelled_bytes};

fn locale(tag: &str) -> Locale {
    tag.parse().expect("a language tag")
}

#[test]
fn languages_are_named_like_the_system_dictionaries() {
    assert_eq!(checker_language(&locale("en-US"), &[]), "en_US");
    assert_eq!(checker_language(&locale("da"), &[]), "da");
    assert_eq!(checker_language(&locale("pt-Latn-BR"), &[]), "pt_BR");
}

#[test]
fn a_page_without_a_language_uses_the_users_first_one() {
    let preferred = [locale("de-AT"), locale("en-GB")];
    assert_eq!(checker_language(&locale("und"), &preferred), "de_AT");
    assert_eq!(checker_language(&locale("fr-FR"), &preferred), "fr_FR");
}

#[test]
fn words_after_emoji_keep_their_place() {
    let text = "😀 helo é wrld";
    let bytes = misspelled_bytes(text, 3..7).expect("a word");
    assert_eq!(&text[bytes], "helo");
    let bytes = misspelled_bytes(text, 10..14).expect("a word");
    assert_eq!(&text[bytes], "wrld");
    assert_eq!(misspelled_bytes(text, 4..4), None);
}
