use super::expand;

fn error(source: &str) -> String {
    expand(&syn::parse_str(source).expect("valid Rust"))
        .expect_err("the derive rejects this")
        .to_string()
}

#[test]
fn rejected_types_say_what_to_write_instead() {
    assert!(error("struct SignUp(String);").contains("struct SignUp { email: String }"));
    assert!(error("enum SignUp { Empty }").contains("needs a struct"));
    assert!(error("struct SignUp<T> { email: T }").contains("generic"));
    assert!(error("struct SignUp { form: String }").contains("`SignUpErrors` uses that name"));
}

#[test]
fn rejected_options_name_the_ones_there_are() {
    let on_struct = |option| {
        error(&format!(
            "#[form({option})] struct SignUp {{ email: String }}"
        ))
    };
    assert!(on_struct("checks = a").contains("`error = Type` or `check = function`"));
    assert!(on_struct("check = a, check = b").contains("given twice"));

    let on_field = |option| {
        error(&format!(
            "struct SignUp {{ #[form({option})] email: String }}"
        ))
    };
    assert!(on_field("error = A").contains("`check = function` or `check_async = function`"));
    assert!(on_field("check_async = a, check_async = b").contains("given twice"));
}
