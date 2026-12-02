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
