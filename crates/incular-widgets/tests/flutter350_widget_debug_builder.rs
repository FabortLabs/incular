use incular_config::Constraints;
use incular_core::{DiagnosticLevel, Size};
use incular_widgets::{
    Builder, Column, Container, Padding, Widget, debug_widget_builder_value,
    internal::{TreeError, WidgetTree},
};

const SELF_SUMMARY: &str = "A build function returned context.widget.";

#[test]
fn mounted_builder_rejects_own_descriptor_before_installing_children() {
    let constraints = Constraints::tight(Size::new(20., 20.));
    for wrapped in [false, true] {
        let mut tree = WidgetTree::new();
        let root = tree
            .mount(
                Builder::new(move |context| {
                    let own = context.current_widget().unwrap().clone();
                    if wrapped {
                        Column::new([
                            Widget::from(Container::empty()),
                            Padding::all(1., own).into(),
                        ])
                        .into()
                    } else {
                        own
                    }
                })
                .into(),
            )
            .unwrap();
        let TreeError::LayoutDiagnostics(error) = tree.layout(constraints).unwrap_err() else {
            panic!("recursive builder must return structured diagnostics");
        };
        assert_eq!(error.diagnostics().len(), 3);
        assert_eq!(error.diagnostics()[0].as_str(), SELF_SUMMARY);
        assert_eq!(
            error.diagnostics()[1].as_str(),
            "The offending widget is: Builder"
        );
        assert_eq!(tree.root(), Some(root));
        assert_eq!(tree.element_count(), 1);

        tree.update(
            root,
            Builder::new(|_| Builder::new(|_| Container::empty().into()).into()).into(),
        )
        .unwrap();
        tree.layout(constraints).unwrap();
        assert_eq!(tree.root(), Some(root));
        assert!(tree.element_count() >= 3);
    }
}

#[test]
fn debug_builder_value_reports_flutter_null_and_identity_parts() {
    let widget: Widget = Container::empty().into();
    let other: Widget = Container::empty().into();
    assert!(debug_widget_builder_value(&widget, Some(&other)).is_ok());
    let missing = debug_widget_builder_value(&widget, None);
    let cloned = widget.clone();
    let recursive = debug_widget_builder_value(&widget, Some(&cloned));
    if !cfg!(debug_assertions) {
        assert!(missing.is_ok());
        assert!(recursive.is_ok());
        return;
    }
    let missing = missing.unwrap_err();
    let recursive = recursive.unwrap_err();
    let parts = missing.diagnostics();
    assert_eq!(parts.len(), 4);
    assert_eq!(parts[0].as_str(), "A build function returned null.");
    assert_eq!(parts[2].as_str(), "Build functions must never return null.");
    assert_eq!(parts[2].level(), DiagnosticLevel::Info);
    assert_eq!(parts[3].level(), DiagnosticLevel::Hint);
    assert_eq!(
        parts[3].as_str(),
        concat!(
            "To return an empty space that causes the building widget to fill available room, ",
            "return \"Container()\". To return an empty space that takes as little room as possible, ",
            "return \"Container(width: 0.0, height: 0.0)\"."
        )
    );

    let recursive_parts = recursive.diagnostics();
    assert_eq!(recursive_parts.len(), 3);
    assert_eq!(recursive_parts[0].as_str(), SELF_SUMMARY);
    assert_eq!(
        recursive_parts[2].as_str(),
        concat!(
            "Build functions must never return their BuildContext parameter's widget or a child ",
            "that contains \"context.widget\". Doing so introduces a loop in the widget tree that ",
            "can cause the app to crash."
        )
    );

    assert_eq!(
        missing.to_string_deep(),
        concat!(
            "FlutterError\n",
            "   A build function returned null.\n",
            "   The offending widget is:\n",
            "     Container\n",
            "   Build functions must never return null.\n",
            "   To return an empty space that causes the building widget to fill\n",
            "   available room, return \"Container()\". To return an empty space\n",
            "   that takes as little room as possible, return \"Container(width:\n",
            "   0.0, height: 0.0)\".\n",
        )
    );
    assert_eq!(
        recursive.to_string_deep(),
        concat!(
            "FlutterError\n",
            "   A build function returned context.widget.\n",
            "   The offending widget is:\n",
            "     Container\n",
            "   Build functions must never return their BuildContext parameter's\n",
            "   widget or a child that contains \"context.widget\". Doing so\n",
            "   introduces a loop in the widget tree that can cause the app to\n",
            "   crash.\n",
        )
    );

    for offending in [&parts[1], &recursive_parts[1]] {
        let node = offending.to_diagnostics_node();
        assert_eq!(node.node_type(), "DiagnosticsProperty<Widget>");
        assert_eq!(
            node.to_string_deep(DiagnosticLevel::Info),
            "The offending widget is:\n  Container\n"
        );
    }
}
