//! Mounted WidgetsApp and explicit neutral widget resource scopes.

use std::{cell::RefCell, rc::Rc};

use incular_config::{Constraints, Locale, LocalizationCatalog, RuntimeEnvironment, TextDirection};
use incular_core::{DiagnosticLevel, Size};
use incular_runtime::Runtime;
use incular_widgets::{
    Builder, DefaultWidgetsLocalizations, Localizations, SizedBox, Widget, WidgetsApp,
    WidgetsLocalizations, debug_check_has_widgets_localizations,
};

fn pump(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(80., 80.)))
        .unwrap();
}

struct Catalog(Vec<Locale>);

impl LocalizationCatalog for Catalog {
    fn supported_locales(&self) -> &[Locale] {
        &self.0
    }

    fn message(&self, _: &Locale, key: &str) -> Option<&str> {
        (key == "copyButtonLabel").then_some("Copier")
    }
}

#[test]
fn only_the_actual_widget_resource_scope_satisfies_the_debug_check() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let output = seen.clone();
    let root = Builder::new(move |outside| {
        let no_scope = debug_check_has_widgets_localizations(outside);
        if cfg!(debug_assertions) {
            let error = no_scope.unwrap_err();
            assert_eq!(
                error.diagnostics()[0].as_str(),
                "No WidgetsLocalizations found."
            );
            assert_eq!(error.diagnostics()[3].level(), DiagnosticLevel::Hint);
            assert_eq!(
                error.diagnostics()[4].to_diagnostics_node().node_type(),
                "DiagnosticsProperty<Element>"
            );
            assert!(error.diagnostics()[5].as_str().contains("root of the tree"));
        } else {
            assert!(no_scope.unwrap());
        }
        assert!(WidgetsLocalizations::maybe_of(outside).is_none());
        let output = output.clone();
        WidgetsApp::new(Builder::new(move |inside| {
            assert!(debug_check_has_widgets_localizations(inside).unwrap());
            let data = WidgetsLocalizations::of(inside).unwrap();
            output.borrow_mut().extend([
                data.copy_button_label().into_owned(),
                data.reorder_item_to_start().into_owned(),
                data.radio_button_unselected_label().into_owned(),
            ]);
            assert_eq!(data.text_direction(), TextDirection::Ltr);
            SizedBox::shrink().into()
        }))
        .checked_mode_banner(false)
        .into()
    });
    let mut runtime = Runtime::new(root.into()).unwrap();
    pump(&mut runtime);
    assert_eq!(
        &*seen.borrow(),
        &["Copy", "Move to the start", "Not selected"]
    );
}

#[test]
fn the_direction_follows_the_locale_without_a_catalog() {
    let locales = ["ar", "en", "he"].map(|tag| tag.parse::<Locale>().unwrap());
    let seen = Rc::new(RefCell::new(None));
    let app = WidgetsApp::new(Builder::new({
        let seen = seen.clone();
        move |context| {
            let widgets = WidgetsLocalizations::of(context).unwrap();
            *seen.borrow_mut() = Some((widgets.text_direction(), context.text_direction()));
            SizedBox::shrink().into()
        }
    }))
    .supported_locales(locales.clone())
    .checked_mode_banner(false);
    let mut runtime = Runtime::new(app.into()).unwrap();
    for (locale, direction) in
        locales
            .into_iter()
            .zip([TextDirection::Rtl, TextDirection::Ltr, TextDirection::Rtl])
    {
        runtime.set_environment(RuntimeEnvironment {
            locales: vec![locale],
            ..Default::default()
        });
        pump(&mut runtime);
        assert_eq!(*seen.borrow(), Some((direction, Some(direction))));
    }
}

#[test]
fn a_typed_localization_scope_can_override_the_default_resource_without_a_design_system() {
    let locale: Locale = "fr".parse().unwrap();
    let probe = Builder::new(|context| {
        assert!(debug_check_has_widgets_localizations(context).unwrap());
        let widgets = WidgetsLocalizations::of(context).unwrap();
        assert_eq!(widgets.copy_button_label(), "Copier");
        assert_eq!(widgets.reorder_item_up(), "Move up");
        assert_eq!(widgets.cut_button_label(), "Cut");
        SizedBox::shrink().into()
    });
    let root = DefaultWidgetsLocalizations::load()
        .wrap(WidgetsLocalizations::new(locale.clone(), Catalog(vec![locale])).wrap(probe));
    let mut runtime = Runtime::new(root).unwrap();
    pump(&mut runtime);

    let locale: Locale = "fr".parse().unwrap();
    let generic: Widget = Localizations::new(
        locale,
        Catalog(Vec::new()),
        Builder::new(|context| {
            assert!(WidgetsLocalizations::maybe_of(context).is_none());
            SizedBox::shrink().into()
        }),
    )
    .into();
    let mut runtime = Runtime::new(generic).unwrap();
    pump(&mut runtime);
}
