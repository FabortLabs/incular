use std::{cell::Cell, rc::Rc};

use incular_config::{Constraints, RuntimeEnvironment};
use incular_core::{DiagnosticLevel, Size};
use incular_widgets::{
    Builder, LookupBoundary, MediaQuery, SizedBox, Table, Widget, debug_check_has_media_query,
    debug_check_has_table,
    internal::{Key, WidgetTree},
};

fn constraints() -> Constraints {
    Constraints::tight(Size::new(100., 100.))
}

#[test]
fn table_debug_check_describes_missing_ancestor_and_accepts_self_and_bounded_child() {
    let mut tree = WidgetTree::new();
    tree.mount(
        Builder::new(|context| {
            let failure = debug_check_has_table(context);
            if cfg!(debug_assertions) {
                let failure = failure.unwrap_err();
                assert_eq!(failure.diagnostics().len(), 4);
                assert_eq!(
                    failure.diagnostics()[2].to_diagnostics_node().node_type(),
                    "DiagnosticsProperty<Element>"
                );
                assert_eq!(
                    failure.to_string_deep(),
                    concat!(
                        "FlutterError\n",
                        "   No Table widget found.\n",
                        "   Builder widgets require a Table widget ancestor.\n",
                        "   The specific widget that could not find a Table ancestor was:\n",
                        "     Builder\n",
                        "   The ownership chain for the affected widget is: \"Builder ←\n     [root]\"\n",
                    )
                );
            } else {
                assert!(failure.unwrap());
            }
            SizedBox::shrink().into()
        })
        .into(),
    )
    .unwrap();
    tree.layout(constraints()).unwrap();

    let mut tree = WidgetTree::new();
    let row = LookupBoundary::new(Builder::new(|context| {
        assert!(debug_check_has_table(context).unwrap());
        SizedBox::shrink().into()
    }));
    let root = tree.mount(Table::new(1, [row]).into()).unwrap();
    tree.layout(constraints()).unwrap();
    assert!(
        tree.with_element_context(root, debug_check_has_table)
            .unwrap()
            .unwrap()
    );
}

#[test]
fn media_query_debug_check_rejects_host_metrics_but_reads_explicit_scopes_without_subscribing() {
    let mut tree = WidgetTree::new();
    tree.set_environment(RuntimeEnvironment {
        viewport: Size::new(900., 600.),
        ..Default::default()
    });
    tree.mount(
        Builder::new(|context| {
            assert_eq!(MediaQuery::maybe_size_of(context), None);
            assert_eq!(context.viewport(), Size::new(900., 600.));
            let failure = debug_check_has_media_query(context);
            if cfg!(debug_assertions) {
                let failure = failure.unwrap_err();
                let parts = failure.diagnostics();
                assert_eq!(parts.len(), 5);
                assert_eq!(
                    parts[2].to_diagnostics_node().node_type(),
                    "DiagnosticsProperty<Element>"
                );
                assert_eq!(parts[4].level(), DiagnosticLevel::Hint);
                assert_eq!(
                    failure.to_string_deep(),
                    concat!(
                        "FlutterError\n",
                        "   No MediaQuery widget ancestor found.\n",
                        "   Builder widgets require a MediaQuery widget ancestor.\n",
                        "   The specific widget that could not find a MediaQuery ancestor\n",
                        "   was:\n",
                        "     Builder\n",
                        "   The ownership chain for the affected widget is: \"Builder ←\n     [root]\"\n",
                        "   No MediaQuery ancestor could be found starting from the context\n",
                        "   that was passed to MediaQuery.of(). This can happen because the\n",
                        "   context used is not a descendant of a View widget, which\n",
                        "   introduces a MediaQuery.\n",
                    )
                );
            } else {
                assert!(failure.unwrap());
            }
            SizedBox::shrink().into()
        })
        .into(),
    )
    .unwrap();
    tree.layout(constraints()).unwrap();

    let builds = Rc::new(Cell::new(0));
    let child = Widget::from(Builder::new({
        let builds = builds.clone();
        move |context| {
            assert!(debug_check_has_media_query(context).unwrap());
            builds.set(builds.get() + 1);
            SizedBox::shrink().into()
        }
    }))
    .with_key("observed");
    let media = |width| {
        Widget::from(MediaQuery::new(
            RuntimeEnvironment {
                viewport: Size::new(width, 100.),
                ..Default::default()
            },
            child.clone(),
        ))
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(media(100.)).unwrap();
    tree.layout(constraints()).unwrap();
    assert!(
        tree.with_element_context(root, debug_check_has_media_query)
            .unwrap()
            .unwrap()
    );
    assert_eq!(builds.get(), 1);

    let child_id = tree.element_with_key(&Key::from("observed")).unwrap();
    tree.update(root, media(200.)).unwrap();
    tree.layout(constraints()).unwrap();
    assert_eq!(
        tree.element_with_key(&Key::from("observed")),
        Some(child_id)
    );
    assert_eq!(builds.get(), 1);
}
