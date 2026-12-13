use incular_core::{Category, DocumentationIcon, Summary};

#[test]
fn category_keeps_all_sections_in_their_original_order() {
    const SECTIONS: &[&str] = &["First section", "Second section", "Third section"];
    const CATEGORY: Category<'static> = Category::new(SECTIONS);
    assert_eq!(CATEGORY.sections, SECTIONS);

    let section = String::from("Own section");
    let entries = [section.as_str(), "Nested"];
    assert_eq!(Category::new(&entries).sections, entries);
}

#[test]
fn documentation_icon_keeps_its_url_text_without_validation() {
    const ICON: DocumentationIcon<'static> = DocumentationIcon::new("Test String");
    assert_eq!(ICON.url, "Test String");
    let url = String::from("https://example.invalid/icons/example%20one.png");
    assert_eq!(DocumentationIcon::new(&url).url, url);
}

#[test]
fn summary_keeps_the_given_text_without_filtering_it() {
    const SUMMARY: Summary<'static> = Summary::new("Test String");
    assert_eq!(SUMMARY.text, "Test String");
    let text = String::from("  A short summary\n");
    assert_eq!(Summary::new(&text).text, text);
}
