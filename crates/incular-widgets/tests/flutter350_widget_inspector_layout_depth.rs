#![cfg(feature = "devtools")]

use incular_config::{Constraints, FlexFit};
use incular_core::{Color, Size};
use incular_devtools_protocol::{DebugValue, DevWindowId, NodeDetails};
use incular_widgets::{
    Center, ColoredBox, Directionality, Flexible, Padding, Row, SizedBox, Text, TextDirection,
    View, Widget, WidgetsApp,
    internal::{ElementId, WidgetTree},
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

fn mount(widget: impl Into<Widget>) -> (WidgetTree, ElementId) {
    let mut tree = WidgetTree::new();
    let root = tree.mount(widget.into()).unwrap();
    tree.layout(Constraints::tight(VIEW)).unwrap();
    (tree, root)
}

fn inspect(tree: &WidgetTree, element: ElementId) -> NodeDetails {
    let id = tree.devtools_id_for_element(element).unwrap();
    tree.devtools_node_details(element, id, DevWindowId::new(1, 1))
        .unwrap()
}

/// widget_inspector_test.dart:5547
#[test]
fn root_view_inspection_reports_the_tight_viewport_without_parent_data() {
    let (tree, root) = mount(View::primary(Directionality::new(
        TextDirection::Ltr,
        Center::new(Row::new([
            Widget::from(Flexible::new(ColoredBox::new(Color::WHITE, Text::new("a")))),
            Widget::from(Text::new("b")),
        ])),
    )));
    let layout = inspect(&tree, root).layout.unwrap();
    assert_eq!(layout.parent, None);
    assert_eq!(layout.parent_flex, None);
    assert_eq!(
        layout.incoming_constraints,
        Some(DebugValue::Constraints {
            min_width: 800.,
            max_width: 800.,
            min_height: 600.,
            max_height: 600.,
        })
    );
    assert_eq!(layout.resolved_size, [800., 600.]);
    assert_eq!(layout.local_offset, [0., 0.]);
}

/// widget_inspector_test.dart:5730
#[test]
fn selected_leaf_layout_query_does_not_walk_the_enclosing_application() {
    let leaf = Widget::from(ColoredBox::new(
        Color::rgba(0, 0, 255, 255),
        SizedBox::expand(),
    ))
    .with_key("ColoredBox");
    let (tree, _) = mount(WidgetsApp::new(leaf));
    let leaf = tree.element_with_key(&"ColoredBox".into()).unwrap();
    let first = inspect(&tree, leaf);
    let next = inspect(&tree, leaf);
    assert_eq!(first.type_name, "ColoredBox");
    assert_eq!(first.layout, next.layout);
    assert_eq!(first.state.layouts, next.state.layouts);
    assert_eq!(next.layout.unwrap().resolved_size, [800., 600.]);
}

/// widget_inspector_test.dart:5752
#[test]
fn nested_padding_under_a_loose_flex_slot_can_be_inspected_without_recursing_into_parents() {
    let padding = Widget::from(Padding::all(0., Text::new("a"))).with_key("chosen-padding");
    let box_child = Widget::from(SizedBox::new().child(padding)).with_key("inner-size");
    let (tree, _) = mount(Directionality::new(
        TextDirection::Ltr,
        Center::new(Row::new([Flexible::new(ColoredBox::new(
            Color::WHITE,
            box_child,
        ))
        .fit(FlexFit::Loose)])),
    ));
    let padding = tree.element_with_key(&"chosen-padding".into()).unwrap();
    let inner = tree.element_with_key(&"inner-size".into()).unwrap();
    let expected_parent = tree.devtools_id_for_element(inner);
    let first = inspect(&tree, padding);
    let second = inspect(&tree, padding);
    assert_eq!(first.type_name, "Padding");
    assert_eq!(first.state.layouts, second.state.layouts);
    assert_eq!(first.layout, second.layout);
    let layout = first.layout.unwrap();
    assert_eq!(layout.parent, expected_parent);
    assert_eq!(layout.padding, Some([0.; 4]));
    assert!(layout.resolved_size.iter().all(|extent| *extent > 0.));
    assert_eq!(layout.parent_flex, None);
}

/// widget_inspector_test.dart:5390
#[test]
fn centered_flex_layout_explorer_reports_the_real_box_parent() {
    use incular_core::DiagnosticLevel;
    use incular_devtools_protocol::LayoutDetails;
    use incular_text::{TextEngine, TextStyle};

    let font = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH");
    let pinned = font.is_some();
    let mut tree = if let Some(font) = font {
        let mut engine = TextEngine::with_system_fonts(false);
        assert!(engine.register_font_bytes_as("FlutterTest", std::fs::read(font).unwrap()));
        WidgetTree::with_text_engine(engine)
    } else {
        WidgetTree::new()
    };
    let text = |label: &str| {
        let mut style = TextStyle::new().font_size(14.);
        if pinned {
            style = style.font_family("FlutterTest");
        }
        Text::new(label).style(style)
    };
    let row = Widget::from(Row::new([
        Widget::from(Flexible::new(ColoredBox::new(
            Color::rgba(0, 255, 0, 255),
            text("a"),
        ))),
        Widget::from(text("b")),
    ]))
    .with_key("explorer-row");
    let center = Widget::from(Center::new(row)).with_key("explorer-center");
    tree.mount(Directionality::new(TextDirection::Ltr, center).into())
        .unwrap();
    tree.layout(Constraints::tight(VIEW)).unwrap();

    let row = tree.element_with_key(&"explorer-row".into()).unwrap();
    let center = tree.element_with_key(&"explorer-center".into()).unwrap();
    let reported = inspect(&tree, row);
    let parent = inspect(&tree, center);
    assert_eq!(reported.type_name, "Row");
    assert_eq!(parent.type_name, "Center");
    assert_eq!(
        parent
            .properties
            .iter()
            .find(|property| property.name == "alignment")
            .map(|property| property.editable),
        Some(false),
    );
    let layout = reported.layout.as_ref().unwrap();
    assert_eq!(layout.parent, tree.devtools_id_for_element(center));
    assert_eq!(layout.parent_flex, None);
    assert_eq!(
        layout.incoming_constraints,
        Some(DebugValue::Constraints {
            min_width: 0.,
            min_height: 0.,
            max_width: 800.,
            max_height: 600.,
        })
    );
    assert_eq!(layout.resolved_size[0], 800.);
    assert_eq!(
        layout.local_offset,
        [0., (600. - layout.resolved_size[1]) / 2.]
    );
    if pinned {
        assert_eq!(layout.resolved_size, [800., 14.]);
        assert_eq!(layout.local_offset, [0., 293.]);
    }
    assert!(
        matches!(&layout.details, LayoutDetails::Flex { axis, children, .. }
        if axis == "horizontal" && children.len() == 2)
    );
    let diagnostics = tree.element_diagnostics(row).unwrap();
    assert!(
        diagnostics
            .to_string_deep(DiagnosticLevel::Info)
            .contains("RenderFlex")
    );
    let repeated = inspect(&tree, row);
    assert_eq!(repeated.layout, reported.layout);
    assert_eq!(repeated.state.layouts, reported.state.layouts);
}

#[test]
fn center_to_align_keeps_geometry_but_replaces_the_local_child() {
    use incular_config::Alignment;
    use incular_widgets::Align;

    let scene = |center| -> Widget {
        let leaf =
            Widget::from(SizedBox::new().width(40.).height(20.)).with_key("same-local-child");
        let alignment: Widget = if center {
            Center::new(leaf).into()
        } else {
            Align::new(Alignment::CENTER, leaf).into()
        };
        Directionality::new(TextDirection::Ltr, alignment).into()
    };
    let (mut tree, root) = mount(scene(true));
    let leaf = |tree: &WidgetTree| tree.element_with_key(&"same-local-child".into()).unwrap();
    let before = leaf(&tree);
    let bounds = tree.element_bounds(before).unwrap();
    assert_eq!(bounds.origin, incular_core::Offset::new(380., 290.));
    assert_eq!(bounds.size, Size::new(40., 20.));

    tree.update(root, scene(true)).unwrap();
    tree.layout(Constraints::tight(VIEW)).unwrap();
    assert_eq!(leaf(&tree), before);
    tree.update(root, scene(false)).unwrap();
    tree.layout(Constraints::tight(VIEW)).unwrap();
    let align_child = leaf(&tree);
    assert_ne!(align_child, before);
    assert_eq!(tree.element_bounds(align_child), Some(bounds));
    tree.update(root, scene(false)).unwrap();
    tree.layout(Constraints::tight(VIEW)).unwrap();
    assert_eq!(leaf(&tree), align_child);
}
