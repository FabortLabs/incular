//! Native preview factory declarations compile without system or design features.

use incular::widgets::Widget;

mod preview_factories {
    incular::widget_preview! {
        pub fn greeting() {
            incular::widgets::Text::new("Hello").into()
        }
    }
    incular::widget_preview! {
        "Named greeting";
        pub fn named() {
            greeting()
        }
    }
}

#[test]
fn widget_preview_macro_exports_callable_widget_factories() {
    let factories: [fn() -> Widget; 2] = [preview_factories::greeting, preview_factories::named];
    assert!(
        factories
            .into_iter()
            .all(|factory| factory().debug_type_name() == "Text")
    );
}
