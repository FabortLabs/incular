use std::collections::BTreeSet;

use incular_config::{Locale, LocaleResolver, MessageArgument, MessageSet, PluralCategory};
use incular_messages::{
    Argument, Kind, Mismatch, Part, Parts, Signature, integer_plurals, method_name,
    missing_ordinals, missing_plurals, ordinals, plain_text, swallowed_argument,
};

fn texts(pattern: &str, in_plural: bool) -> String {
    Parts::new(pattern, in_plural)
        .map(|part| match part.expect("a valid pattern") {
            Part::Text(text) => text.to_owned(),
            Part::Count => "<#>".to_owned(),
            Part::Argument { name, .. } => format!("<{name}>"),
        })
        .collect()
}

fn mistake(pattern: &str) -> String {
    Signature::of(pattern)
        .expect_err("a mistake in the pattern")
        .to_string()
}

#[test]
fn apostrophes_quote_only_braces() {
    assert_eq!(texts("Don't {verb} it", false), "Don't <verb> it");
    assert_eq!(texts("It''s {name}''s", false), "It's <name>'s");
    assert_eq!(texts("'{name}' is {name}", false), "{name} is <name>");
    assert_eq!(texts("'{it''s}'", false), "{it's}");
    assert_eq!(texts("# and '#'", false), "# and '#'");
    assert_eq!(texts("# and '#'", true), "<#> and #");
    assert_eq!(texts("naïve '{' ünï", false), "naïve { ünï");
    assert_eq!(plain_text("Don''t '{'"), "Don't {");
}

#[test]
fn cases_nest() {
    let pattern = "{n, plural, =0 {none} other {{who, select, me {my #} other {{who}''s '}'}}}}";
    let Some(Ok(Part::Argument { name, kind })) = Parts::new(pattern, false).next() else {
        panic!("one argument");
    };
    let Kind::Plural(cases) = kind else {
        panic!("a plural");
    };
    let cases: Vec<_> = cases.map(Result::unwrap).collect();
    assert_eq!(name, "n");
    assert_eq!(cases[0], ("=0", "none"));
    assert_eq!(cases[1].0, "other");

    let signature = Signature::of(pattern).unwrap();
    assert_eq!(signature.arguments["n"], Argument::Number);
    let choices = BTreeSet::from(["me".to_owned(), "other".to_owned()]);
    assert_eq!(signature.arguments["who"], Argument::Choice(choices));
}

#[test]
fn mistakes_say_what_to_write() {
    assert!(mistake("{name").contains("`{` without its `}`"));
    assert!(mistake("name}").contains("`}` without its `{`"));
    assert!(mistake("{}").contains("not an argument such as `{name}`"));
    assert!(mistake("{day, date}").contains("`number`"));
    assert!(mistake("{n, plural}").contains("no cases"));
    assert!(mistake("{n, plural, one {a}}").contains("needs the case `other`"));
    assert!(mistake("{n, plural, 1 {a} other {b}}").contains("use `=0`"));
    assert!(mistake("{n, plural, one a other {b}}").contains("`one {…}`"));
    assert!(mistake("{n, select, a {} a {} other {}}").contains("`a` twice"));
    assert!(mistake("{n, plural, other {}}{n, select, other {}}").contains("both"));
}

#[test]
fn a_translation_takes_the_arguments_of_the_message() {
    let of = |pattern| Signature::of(pattern).unwrap();
    let message = of("{who, select, me {I} other {{name}}} {n, plural, one {#} other {#}}");
    let same = of("{name} {who, select, other {x}} {n, plural, few {#} other {#}}");
    assert_eq!(message.mismatches(&same), []);
    assert_eq!(message.mismatches(&of("{n} {who} {name}")), []);
    assert_eq!(
        message.mismatches(&of("{nam} {who, select, you {} other {}} {name, number}")),
        [
            Mismatch::Unknown("nam".into()),
            Mismatch::Kind("name".into()),
            Mismatch::UnknownCase {
                argument: "who".into(),
                case: "you".into()
            },
            Mismatch::Missing("n".into()),
        ]
    );
}

#[test]
fn keys_become_method_names() {
    for key in ["cartItems", "cart.items", "cart-items", "cart_items"] {
        assert_eq!(method_name(key).as_deref(), Some("cart_items"), "{key}");
    }
    assert_eq!(method_name("step2Title").as_deref(), Some("step2_title"));
    assert_eq!(method_name("2nd"), None);
    assert_eq!(method_name("größe"), None);
    assert_eq!(method_name(""), None);
}

/// The table has to agree with the rules that pick the case at run time.
#[test]
fn listed_plural_cases_are_those_of_icu() {
    let languages = "id ja ko lo ms my th vi yue zh af bg bn ca da de el en es et eu fa fi fil fr \
                     gl gu hi hu hy is it ka kk kn ky mk ml mn mr nb ne nl nn no pa pt si sq sv sw \
                     ta te tr ur uz bs cs hr lt ro sk sr be pl ru uk lv he sl ga ar cy";
    for language in languages.split_whitespace() {
        let locale: Locale = language.parse().unwrap();
        let used: BTreeSet<_> = (0..200)
            .map(
                |number| match LocaleResolver::plural_category(&locale, number).unwrap() {
                    PluralCategory::Zero => "zero",
                    PluralCategory::One => "one",
                    PluralCategory::Two => "two",
                    PluralCategory::Few => "few",
                    PluralCategory::Many => "many",
                    PluralCategory::Other => "other",
                },
            )
            .filter(|case| *case != "other")
            .collect();
        let listed = integer_plurals(language).expect("listed");
        assert_eq!(used, listed.iter().copied().collect(), "{language}");
        // `=1` may stand for `one` only where no other number is one.
        let is_one = |number| {
            LocaleResolver::plural_category(&locale, number).unwrap() == PluralCategory::One
        };
        let one_is_more = (0..200).any(|number| number != 1 && is_one(number));
        let cases = listed.iter().filter(|case| **case != "one");
        let cases = cases
            .map(|case| (*case).to_owned())
            .chain(["=1".to_owned()]);
        let missing = missing_plurals(language, &cases.collect());
        assert_eq!(missing.contains(&"one"), one_is_more, "{language}");
    }
    assert_eq!(integer_plurals("tlh"), None);
}

/// Shows the case that ICU picks for a rank in the only language of the set.
fn ordinal(set: &'static MessageSet, rank: u64) -> String {
    let texts = set.embedded(0).unwrap();
    texts.format(0, &[("n", MessageArgument::Number(&rank.into()))])
}

#[test]
fn listed_ordinal_cases_are_those_of_icu() {
    const PATTERN: &str = "{n, selectordinal, zero {zero} one {one} two {two} few {few} \
                           many {many} other {other}}";
    let languages = "id ja ko af bg bn ca da de el en es et eu fa fi fil fr ga gl gu he hi hu hy \
                     is it ka kk kn ky lo mk ml mn mr ms my nb ne nl nn no pa pt ro ru si sl sq sr \
                     sv sw ta te th tr uk ur uz vi yue zh ar be bs cs cy hr lt lv pl sk";
    for language in languages.split_whitespace() {
        let set: &'static MessageSet = Box::leak(Box::new(MessageSet {
            names: &[("a", true)],
            languages: Box::leak(Box::new([language])),
            texts: &[Some(&[PATTERN])],
            folder: "",
            source: None,
        }));
        let used: BTreeSet<_> = (0..1000)
            .map(|rank| ordinal(set, rank))
            .filter(|case| case != "other")
            .collect();
        let listed = ordinals(language).iter().map(|case| (*case).to_owned());
        assert_eq!(used, listed.collect(), "{language}");
        if used.contains("one") {
            let one_is_more = (2..1000).any(|rank| ordinal(set, rank) == "one");
            let missing = missing_ordinals(language, &BTreeSet::from(["=1".to_owned()]));
            assert_eq!(missing.contains(&"one"), one_is_more, "{language}");
        }
    }
}

#[test]
fn an_apostrophe_before_an_argument_is_found() {
    for (pattern, argument) in [
        ("Bienvenue à l'{name}", Some("name")),
        ("{who} et l'{who} d'une", Some("who")),
        ("l''{name}", None),
        ("l''''{name}", None),
        ("write '{name}'", None),
        ("a '{' and {name}", None),
        ("d'une {name}", None),
    ] {
        assert_eq!(swallowed_argument(pattern), argument, "{pattern}");
    }
}

#[test]
fn a_plural_covers_the_cases_of_its_language() {
    let missing = |language, pattern| {
        let signature = Signature::of(pattern).unwrap();
        missing_plurals(language, &signature.plurals[0].1)
    };
    assert_eq!(missing("en", "{n, plural, =0 {none} other {#}}"), ["one"]);
    assert_eq!(missing("en", "{n, plural, =1 {one} other {#}}"), [""; 0]);
    assert_eq!(missing("ja", "{n, plural, other {#}}"), [""; 0]);
    let russian = "{n, plural, =1 {#} few {#} other {#}}";
    assert_eq!(missing("ru", russian), ["one", "many"], "21 is `one` too");
    assert_eq!(missing("tlh", "{n, plural, other {#}}"), [""; 0]);
}
