use super::expand;

fn error(source: &str) -> String {
    expand(&syn::parse_str(source).expect("valid Rust"))
        .expect_err("the derive rejects this")
        .to_string()
}

#[test]
fn rejected_types_say_what_to_write_instead() {
    for source in ["struct Cart(u32);", "struct Cart;", "struct Cart {}"] {
        assert!(error(source).contains("needs named fields"), "{source}");
    }
    assert!(error("enum Cart { Empty }").contains("needs a struct"));
    for source in [
        "struct Cart<T> { item: T }",
        "struct Cart<'a> { id: &'a str }",
    ] {
        assert!(error(source).contains("generic"), "{source}");
    }
}
