use std::{fs, path::PathBuf, process};

use super::{Input, expand};

/// A folder of languages that is gone after the test.
struct Files(PathBuf);

impl Files {
    fn new(test: &str, files: &[(&str, &str)]) -> Self {
        let root = std::env::temp_dir().join(format!("incular-{test}-{}", process::id()));
        fs::create_dir_all(root.join("lang")).expect("a folder for the test");
        for (name, text) in files {
            fs::write(root.join("lang").join(name), text).expect("a file for the test");
        }
        Self(root)
    }

    fn expand(&self, input: &str) -> Result<String, String> {
        let input: Input = syn::parse_str(input).map_err(|error| error.to_string())?;
        expand(&input, &self.0)
            .map(|tokens| tokens.to_string())
            .map_err(|error| error.to_string())
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn mistakes(test: &str, english: &str, polish: &str) -> String {
    Files::new(test, &[("en.toml", english), ("pl.toml", polish)])
        .expand(r#"Texts, "lang", ["en", "pl"]"#)
        .expect_err("a mistake")
}

#[test]
fn languages_must_have_the_same_messages() {
    let error = mistakes("same", "a = 'A'\nb = 'B'", "a = 'A'\nc = 'C'");
    assert!(error.contains("pl.toml: `b` is missing"), "{error}");
    assert!(error.contains("pl.toml: `c` is not in en.toml"), "{error}");
}

#[test]
fn messages_must_take_the_same_arguments() {
    let error = mistakes("arguments", "a = '{name}'", "a = '{nam}'");
    assert!(
        error.contains("`a` uses `{nam}`, which nobody passes"),
        "{error}"
    );
    assert!(error.contains("`a` does not use `{name}`"), "{error}");
}

#[test]
fn plurals_must_have_the_cases_of_the_language() {
    let plural = "a = '{n, plural, one {#} other {#}}'";
    let error = mistakes("plurals", plural, plural);
    assert!(
        error.contains("pl.toml: `a` needs the case `few` of `n`"),
        "{error}"
    );
    assert!(
        error.contains("`many`") && !error.contains("en.toml"),
        "{error}"
    );
}

#[test]
fn keys_must_become_distinct_methods() {
    let error = mistakes("keys", "aB = ''\na_b = ''\n'1' = ''\nof = ''", "");
    assert!(
        error.contains("`aB` and `a_b` are both the method `a_b`")
            || error.contains("`a_b` and `aB` are both the method `a_b`"),
        "{error}"
    );
    assert!(error.contains("`1` cannot be a method"), "{error}");
    assert!(error.contains("`of` is a method of every"), "{error}");
}

#[test]
fn files_must_be_listed_and_exist() {
    let files = Files::new(
        "files",
        &[("en.arb", "{}"), ("fr.toml", ""), ("de.json", "{}")],
    );
    let error = |input| files.expand(input).expect_err("a mistake");
    assert!(error(r#"T, "lang", ["en"]"#).contains("add \"fr\" to the languages"));
    assert!(error(r#"T, "lang", ["en", "es"]"#).contains("no texts for `es`: create"));
    assert!(error(r#"T, "lang", ["en", "x"]"#).contains("not a language tag"));
    assert!(error(r#"T, "lang", ["en", "fr"], load"#).contains("use fr.arb or fr.json"));
    assert!(error(r#"T, "lang", []"#).contains("name the languages"));
    assert!(error(r#"T, "lang", ["en"], lod"#).contains("expected `load`"));
}

#[test]
fn a_language_that_loads_is_not_in_the_program() {
    let files = Files::new(
        "load",
        &[
            ("en.arb", r#"{"a": "Hello"}"#),
            ("fr.arb", r#"{"a": "Bonjour"}"#),
        ],
    );
    let embedded = files.expand(r#"T, "lang", ["en", "fr"]"#).unwrap();
    assert!(embedded.contains("Hello") && embedded.contains("Bonjour"));
    let loads = files.expand(r#"T, "lang", ["en", "fr"], load"#).unwrap();
    assert!(loads.contains("Hello") && !loads.contains("Bonjour"));
}

#[test]
fn mistakes_in_a_file_are_named() {
    let files = Files::new(
        "arb",
        &[
            (
                "en.arb",
                r#"{"a": "A", "a": "B", "b": "{day}", "c": "{n}",
                "@b": {"placeholders": {"day": {"type": "DateTime"}}},
                "@c": {"placeholders": {"n": {"type": "int", "format": "compact"}}}}"#,
            ),
            ("fr.toml", ""),
            ("fr.json", "{}"),
        ],
    );
    let error = |input| files.expand(input).expect_err("a mistake");
    let english = error(r#"T, "lang", ["en"]"#);
    assert!(english.contains("en.arb: `a` is there twice"), "{english}");
    assert!(english.contains("`b` has a `format` or a date for `day`"));
    assert!(english.contains("`c` has a `format` or a date for `n`"));
    let french = error(r#"T, "lang", ["en", "fr"]"#);
    assert!(
        french.contains("fr.toml and fr.json are both the texts for `fr`"),
        "{french}"
    );
    assert!(error(r#"T, "../lang", ["en"], load"#).contains("name of a folder of assets"));
}

#[test]
fn a_language_tag_is_one_that_icu_reads() {
    for tag in [
        "en",
        "fil",
        "pt-BR",
        "zh-Hant-TW",
        "es-419",
        "ca-valencia",
        "de-1996",
    ] {
        assert!(super::is_tag(tag), "{tag}");
    }
    for tag in [
        "",
        "e",
        "en-USA",
        "es-lat",
        "zh-cmn-Hans",
        "en_US",
        "en-US-Latn",
    ] {
        assert!(!super::is_tag(tag), "{tag}");
    }
}

#[test]
fn an_apostrophe_or_a_name_that_misleads_is_a_mistake() {
    let error = mistakes(
        "names",
        "a = '{name}'\nb = '{userName} {user_name}'\nc = '{n, select, 1 {} other {}}'\n\
         d = '{n, select, aB {} a_b {} other {}}'\ntranslations = 'T'",
        "a = \"l'{name}\"\ntranslations = 'T'",
    );
    assert!(
        error.contains("pl.toml: `a` has an apostrophe before `{name}`"),
        "{error}"
    );
    assert!(error.contains("write `''{name}`"), "{error}");
    assert!(error.contains("`{userName}` and `{user_name}`"), "{error}");
    assert!(error.contains("the case `1` of `n`"), "{error}");
    assert!(error.contains("`aB` and `a_b` of `n`"), "{error}");
    assert!(!error.contains("translations"), "{error}");
}

#[test]
fn texts_share_the_type_of_a_choice() {
    let files = Files::new(
        "choices",
        &[(
            "en.toml",
            "a = '{who, select, me {} other {}} {how, select, x {} other {}}'\n\
             b = '{who, select, me {I} other {}} {how, select, y {} other {}}'",
        )],
    );
    let code = files.expand(r#"T, "lang", ["en"]"#).unwrap();
    assert_eq!(code.matches("enum TWho ").count(), 1, "{code}");
    assert!(code.contains("enum TAHow ") && code.contains("enum TBHow "));
}
