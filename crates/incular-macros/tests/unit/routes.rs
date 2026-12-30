use super::{expand, expand_param, kebab_case};

fn error(source: &str) -> String {
    expand(&syn::parse_str(source).expect("valid Rust"))
        .expect_err("the derive rejects this")
        .to_string()
}

/// The error for one route with the field `id: u64`.
fn path_error(path: &str) -> String {
    error(&format!(
        "enum Route {{ #[route({path:?})] Note {{ id: u64 }} }}"
    ))
}

#[test]
fn a_path_and_its_fields_have_to_agree() {
    assert!(path_error("/notes/{ib}").contains("`Note` has no field `ib`; it has `id`"));
    assert!(path_error("/notes").contains("add it, for example as \"/notes?{id}\""));
    assert!(path_error("/{id}/{id}").contains("`id` more than once"));
    assert!(error("enum Route { #[route(\"/{0}\")] Home }").contains("it has no fields"));
    let missing = "enum Route { #[route(\"/{0}?{1}#{2}\")] A(u8, u8, u8, u8) }";
    assert!(error(missing).contains("\"/{0}?{1}&{3}#{2}\""));
}

#[test]
fn a_path_has_to_be_well_formed() {
    for (path, message) in [
        ("notes/{id}", "starts with `/`"),
        ("/notes//{id}", "empty part"),
        ("/notes/{id}/", "empty part"),
        ("/note-{id}", "neither plain text nor one `{field}`"),
        ("/my notes/{id}", "neither plain text"),
        ("/{..id}/edit", "nothing can follow"),
        ("/notes?id", "as `{field}` or `name={field}`"),
        ("/notes#id", "what follows `#`"),
    ] {
        assert!(path_error(path).contains(message), "{path}");
    }
    let twice = "enum Route { #[route(\"/?a={0}&a={1}\")] A(u8, u8) }";
    assert!(error(twice).contains("`a` twice"));
}

#[test]
fn only_the_query_can_lack_a_value() {
    for ty in ["Option<u64>", "Vec<u64>", "std::option::Option<u64>"] {
        let source = format!("enum Route {{ #[route(\"/{{id}}\")] Note {{ id: {ty} }} }}");
        assert!(error(&source).contains("put `id` after a `?`"), "{ty}");
    }
}

#[test]
fn two_routes_cannot_have_the_same_path() {
    let same = |a: &str, b: &str| {
        let source = format!("enum Route {{ #[route({a:?})] A(u8), #[route({b:?})] B(u8) }}");
        expand(&syn::parse_str(&source).expect("valid Rust")).is_err()
    };
    assert!(same("/notes/{0}", "/notes/{0}"));
    assert!(same("/notes?a={0}", "/notes?b={0}"));
    assert!(same("/{..0}", "/{..0}"));
    assert!(!same("/notes/{0}", "/notes/{0}/edit"));
    assert!(!same("/notes/{0}", "/notes/{..0}"));
    let named = "enum Route { #[route(\"/{a}\")] A { a: u8 }, #[route(\"/{b}\")] B { b: u8 } }";
    assert!(error(named).contains("\"/{a}\" and \"/{b}\" match the same paths"));
}

#[test]
fn rejected_types_say_what_to_write_instead() {
    assert!(error("struct Route;").contains("needs an enum"));
    assert!(error("enum Route {}").contains("needs an enum"));
    assert!(error("enum Route<T> { A(T) }").contains("generic"));
    assert!(error("enum Route { NotesList }").contains("#[route(\"/notes-list\")]"));
    let param = syn::parse_str("enum Tab { Edit(u8) }").expect("valid Rust");
    let param = expand_param(&param).expect_err("a field").to_string();
    assert!(param.contains("without fields"));
}

#[test]
fn names_become_lowercase_words() {
    for (name, text) in [
        ("Edit", "edit"),
        ("LastEdit", "last-edit"),
        ("PDFFile", "pdf-file"),
        ("Top10", "top10"),
        ("Snake_Case", "snake-case"),
    ] {
        assert_eq!(kebab_case(name), text);
    }
}
