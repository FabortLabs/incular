use std::{cell::RefCell, rc::Rc};

use incular_config::{Constraints, Locale};
use incular_core::Size;
use incular_widgets::{Builder, LocalizationsResolver, SizedBox, internal::WidgetTree};

fn locale(tag: &str) -> Locale {
    tag.parse().unwrap()
}

/// localizations_test.dart:109
#[test]
fn replacing_supported_locales_notifies_after_the_value_is_published() {
    let resolver = LocalizationsResolver::new([locale("en")]);
    let seen = Rc::new(RefCell::new(Vec::new()));
    let _listener = resolver.add_listener({
        let resolver = resolver.clone();
        let seen = seen.clone();
        move || seen.borrow_mut().push(resolver.locale())
    });
    assert_eq!(resolver.locale(), locale("en"));
    assert!(resolver.update([locale("de")]));
    assert_eq!(resolver.locale(), locale("de"));
    assert_eq!(*seen.borrow(), [locale("de")]);
    resolver.dispose();
}

/// localizations_test.dart:131
#[test]
fn a_fresh_supported_list_with_the_same_result_is_silent() {
    let resolver = LocalizationsResolver::new([locale("en"), locale("de")]);
    let listener = resolver.add_listener(|| panic!("effective locale did not change"));
    assert!(!resolver.update(vec![locale("en"), locale("de")]));
    assert_eq!(resolver.locale(), locale("en"));
    drop(listener);
    resolver.dispose();
}

#[test]
fn view_language_changes_only_rebuild_when_the_resolved_locale_moves() {
    let resolver = LocalizationsResolver::new([locale("en-US"), locale("ar-EG")]);
    let reads = Rc::new(RefCell::new(Vec::new()));
    let mut tree = WidgetTree::new();
    tree.mount(
        Builder::new({
            let resolver = resolver.clone();
            let reads = reads.clone();
            move |_| {
                reads.borrow_mut().push(resolver.locale());
                SizedBox::shrink().into()
            }
        })
        .into(),
    )
    .unwrap();
    let bounds = Constraints::tight(Size::new(110., 110.));
    tree.layout(bounds).unwrap();
    assert!(resolver.set_platform_locales([locale("ar-EG")]));
    tree.layout(bounds).unwrap();
    assert!(!resolver.set_platform_locales([locale("ar-AE")]));
    tree.layout(bounds).unwrap();
    assert!(resolver.set_platform_locales([locale("fr-CA")]));
    tree.layout(bounds).unwrap();
    assert!(!resolver.set_platform_locales([locale("de-DE")]));
    tree.layout(bounds).unwrap();
    assert_eq!(
        *reads.borrow(),
        [locale("en-US"), locale("ar-EG"), locale("en-US")]
    );
}
