//! What a page carries for a screen reader.

#[path = "../src/semantic_values.rs"]
mod semantic_values;

use semantic_values::{SliderRange, is_safe_link};

#[test]
fn only_links_that_open_something_harmless_reach_the_page() {
    for url in [
        "https://example.com/a?b=c:d#e",
        "HTTP://example.com",
        "mailto:someone@example.com",
        "tel:+15550100",
        "/settings/a:b",
        "page?next=javascript:x",
        "#part",
        "settings",
    ] {
        assert!(is_safe_link(url), "{url}");
    }
    for url in [
        "",
        "javascript:alert(1)",
        "JavaScript:alert(1)",
        " javascript:alert(1)",
        "java\nscript:alert(1)",
        "java\tscript",
        "data:text/html,x",
        "vbscript:x",
        "file:///etc/passwd",
        "blob:https://example.com/x",
    ] {
        assert!(!is_safe_link(url), "{url:?}");
    }
}

#[test]
fn a_slider_keeps_its_numbers_or_stands_between_two_steps() {
    let range = SliderRange::new(Some(30.), Some(0.), Some(20.), Some(5.));
    assert_eq!((range.value, range.maximum), (20., 20.));
    assert_eq!(range.step, Some(5.));
    let smooth = SliderRange::new(Some(0.3), Some(0.), Some(1.), None);
    assert_eq!((smooth.value, smooth.step), (0.3, None));
    for unknown in [
        SliderRange::new(None, Some(0.), Some(1.), None),
        SliderRange::new(Some(1.), Some(1.), Some(1.), None),
        SliderRange::new(Some(f64::NAN), Some(0.), Some(1.), None),
    ] {
        assert!(unknown.minimum < unknown.value && unknown.value < unknown.maximum);
    }
}
