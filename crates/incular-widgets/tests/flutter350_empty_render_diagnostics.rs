//! Pinned Flutter 3.50.0 rendering/box_test.dart:349 and wrap_test.dart:13.
#![cfg(feature = "devtools")]

use incular_config::{Constraints, EdgeInsets};
use incular_core::Size;
use incular_devtools_protocol::{DebugValue, DevWindowId, NodeDetails};
use incular_widgets::{
    BoxDecoration, DecoratedBox, Padding, TextDirection, Widget, Wrap,
    internal::{ElementId, WidgetTree},
};

fn details(tree: &WidgetTree, element: ElementId) -> NodeDetails {
    tree.devtools_node_details(
        element,
        tree.devtools_id_for_element(element).unwrap(),
        DevWindowId::new(1, 1),
    )
    .unwrap()
}

#[test]
fn an_empty_decoration_distinguishes_unmeasured_bounds_from_measured_size() {
    let empty = || DecoratedBox::empty().decoration(BoxDecoration::default());
    let child = Widget::from(empty()).with_key("decoration");
    let padding = Widget::from(Padding::new(EdgeInsets::all(10.), child)).with_key("padding");
    let mut tree = WidgetTree::new();
    tree.mount(empty().child(padding).into()).unwrap();
    let child = tree.element_with_key(&"decoration".into()).unwrap();
    let padding = tree.element_with_key(&"padding".into()).unwrap();

    let cold = details(&tree, child);
    assert_eq!(cold.type_name, "DecoratedBox");
    assert_eq!(cold.state.layouts, 0);
    assert_eq!(cold.state.paints, 0);
    assert_eq!(cold.state.constraints, None);
    assert_eq!(cold.state.size, None);
    assert_eq!(cold.state.offset, None);
    assert_eq!(cold.state.world_bounds, None);
    assert_eq!(cold.layout, None);
    assert!(tree.children(child).unwrap().is_empty());
    assert!(cold.properties.iter().any(|property| {
        property.name == "background" && property.value == DebugValue::Optional(None)
    }));
    assert!(cold.properties.iter().any(|property| {
        property.name == "borderWidth" && property.value == DebugValue::Float(0.)
    }));

    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let measured = details(&tree, child);
    assert_eq!(measured.render, cold.render);
    assert_eq!(measured.state.layouts, 1);
    assert_eq!(measured.state.paints, 0);
    assert_eq!(measured.state.size, Some([780., 580.]));
    assert_eq!(measured.state.offset, Some([10., 10.]));
    let layout = measured.layout.unwrap();
    assert_eq!(layout.parent, tree.devtools_id_for_element(padding));
    assert_eq!(
        layout.incoming_constraints,
        Some(DebugValue::Constraints {
            min_width: 780.,
            max_width: 780.,
            min_height: 580.,
            max_height: 580.,
        })
    );
    assert_eq!(layout.resolved_size, [780., 580.]);
    assert_eq!(layout.world_bounds, [10., 10., 780., 580.]);
    assert_eq!(measured.properties, cold.properties);
    assert!(tree.paint().commands().is_empty());
}

#[test]
fn genuinely_zero_measured_geometry_is_not_hidden_from_inspection() {
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            DecoratedBox::empty()
                .decoration(BoxDecoration::default())
                .into(),
        )
        .unwrap();
    assert_eq!(details(&tree, root).layout, None);
    tree.layout(Constraints::loose(Size::new(100., 40.)))
        .unwrap();
    let measured = details(&tree, root);
    assert_eq!(measured.state.size, Some([0., 0.]));
    assert_eq!(measured.layout.unwrap().resolved_size, [0., 0.]);
}

#[test]
fn a_cold_wrap_reports_its_default_policies_without_placeholder_geometry() {
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            Wrap::new(std::iter::empty::<Widget>())
                .text_direction(TextDirection::Ltr)
                .into(),
        )
        .unwrap();
    let cold = details(&tree, root);
    assert_eq!(cold.type_name, "Wrap");
    assert_eq!(cold.state.constraints, None);
    assert_eq!(cold.state.size, None);
    assert_eq!(cold.layout, None);
    let render = tree.render_id(root).unwrap();
    assert_eq!(tree.render_needs_layout(render), Some(true));
    assert_eq!(tree.render_needs_paint(render), Some(true));
    for (name, value) in [
        ("direction", DebugValue::Enum("Horizontal".into())),
        ("alignment", DebugValue::Enum("Start".into())),
        ("runAlignment", DebugValue::Enum("Start".into())),
        ("crossAxisAlignment", DebugValue::Enum("Start".into())),
        ("spacing", DebugValue::Float(0.)),
        ("runSpacing", DebugValue::Float(0.)),
        ("childCount", DebugValue::Uint(0)),
    ] {
        assert!(
            cold.properties
                .iter()
                .any(|property| property.name == name && property.value == value),
            "{name}: {value:?}"
        );
    }
    assert!(tree.children(root).unwrap().is_empty());
}

#[test]
fn constraints_transform_inspection_reports_real_alignment_before_layout() {
    use incular_widgets::{Alignment, AlignmentDirectional, ConstraintsTransformBox, SizedBox};

    let new = || ConstraintsTransformBox::empty(ConstraintsTransformBox::unconstrained);
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            new()
                .alignment(Alignment::CENTER)
                .text_direction(TextDirection::Ltr)
                .into(),
        )
        .unwrap();
    let cold = details(&tree, root);
    let render = tree.render_id(root).unwrap();
    assert_eq!(cold.state.constraints, None);
    assert_eq!(cold.state.size, None);
    assert_eq!(cold.layout, None);
    assert_eq!(tree.render_needs_layout(render), Some(true));
    assert_eq!(tree.render_needs_paint(render), Some(true));
    assert!(tree.children(root).unwrap().is_empty());
    for (name, value) in [("alignment", "Alignment.center"), ("textDirection", "Ltr")] {
        assert!(
            cold.properties.iter().any(|property| {
                property.name == name && property.value == DebugValue::Enum(value.into())
            }),
            "missing {name}={value}"
        );
    }

    let leaf = Widget::from(SizedBox::new().width(20.).height(30.)).with_key("leaf");
    tree.update(
        root,
        new()
            .alignment(AlignmentDirectional::TOP_START)
            .text_direction(TextDirection::Rtl)
            .child(leaf)
            .into(),
    )
    .unwrap();
    tree.layout(Constraints::tight(Size::new(80., 60.)))
        .unwrap();
    let updated = details(&tree, root);
    for (name, value) in [
        ("alignment", "AlignmentDirectional.topStart"),
        ("textDirection", "Rtl"),
    ] {
        assert!(
            updated.properties.iter().any(|property| {
                property.name == name && property.value == DebugValue::Enum(value.into())
            }),
            "missing {name}={value}"
        );
    }
    let leaf = tree.element_with_key(&"leaf".into()).unwrap();
    let seen = details(&tree, leaf);
    let layout = seen.layout.unwrap();
    assert_eq!(layout.resolved_size, [20., 30.]);
    assert_eq!(layout.local_offset, [60., 0.]);
    assert_eq!(tree.render_id(root), Some(render));
}
