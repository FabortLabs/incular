//! Pinned Flutter 3.50.0 rendering/table_test.dart:17, plus a real decorated row.
#![cfg(feature = "devtools")]

use incular_config::Constraints;
use incular_core::{Color, Size};
use incular_devtools_protocol::{DebugValue, DevWindowId, NodeDetails};
use incular_widgets::{
    BoxDecoration, SizedBox, Table, TableRow, TextDirection, Widget,
    internal::{ElementId, WidgetTree},
};

fn details(tree: &WidgetTree, id: ElementId) -> NodeDetails {
    tree.devtools_node_details(
        id,
        tree.devtools_id_for_element(id).unwrap(),
        DevWindowId::new(1, 1),
    )
    .unwrap()
}

fn value<'a>(details: &'a NodeDetails, name: &str) -> &'a DebugValue {
    &details
        .properties
        .iter()
        .find(|property| property.name == name)
        .unwrap_or_else(|| panic!("missing table property {name}"))
        .value
}

#[test]
fn an_empty_tight_table_reports_zero_cells_without_claiming_a_zero_size() {
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            Table::from_rows([])
                .unwrap()
                .text_direction(TextDirection::Ltr)
                .into(),
        )
        .unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let snapshot = details(&tree, root);
    assert_eq!(snapshot.type_name, "Table");
    assert_eq!(snapshot.state.size, Some([800., 600.]));
    assert_eq!(
        snapshot.layout.unwrap().incoming_constraints,
        Some(DebugValue::Constraints {
            min_width: 800.,
            max_width: 800.,
            min_height: 600.,
            max_height: 600.,
        })
    );
    let snapshot = details(&tree, root);
    for name in ["columnCount", "rowCount", "cellCount"] {
        assert_eq!(value(&snapshot, name), &DebugValue::Uint(0));
    }
    assert_eq!(value(&snapshot, "configuredColumns"), &DebugValue::Uint(1));
    assert_eq!(
        value(&snapshot, "defaultColumnWidth"),
        &DebugValue::Enum("Flex".into())
    );
    assert_eq!(
        value(&snapshot, "defaultColumnWidthValue"),
        &DebugValue::Float(1.)
    );
    assert!(tree.children(root).unwrap().is_empty());
    assert!(tree.paint().commands().is_empty());
}

#[test]
fn decorative_row_painters_are_not_counted_as_table_cells() {
    let scene = |decorated| {
        let first = TableRow::new([SizedBox::shrink().height(30.), SizedBox::shrink()]);
        let first = if decorated {
            first.decoration(BoxDecoration::new().color(Color::WHITE))
        } else {
            first
        };
        let second = TableRow::new([SizedBox::shrink(), SizedBox::shrink().height(40.)]);
        Widget::from(
            Table::from_rows([first, second])
                .unwrap()
                .text_direction(TextDirection::Ltr),
        )
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(false)).unwrap();
    let bounds = Constraints::loose(Size::new(200., 100.));
    for decorated in [false, true] {
        tree.update(root, scene(decorated)).unwrap();
        tree.layout(bounds).unwrap();
        let snapshot = details(&tree, root);
        assert_eq!(value(&snapshot, "columnCount"), &DebugValue::Uint(2));
        assert_eq!(value(&snapshot, "rowCount"), &DebugValue::Uint(2));
        assert_eq!(value(&snapshot, "cellCount"), &DebugValue::Uint(4));
        assert_eq!(snapshot.state.size, Some([200., 70.]));
        assert_eq!(
            tree.children(root).unwrap().len(),
            if decorated { 5 } else { 4 }
        );
    }
}

#[test]
fn sparse_counts_distinguish_grid_dimensions_from_mounted_cells() {
    use incular_widgets::TableColumnWidth;

    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            Table::sparse(5, 5, [(4, 2, SizedBox::square(40.))])
                .unwrap()
                .default_column_width(TableColumnWidth::Intrinsic)
                .into(),
        )
        .unwrap();
    tree.layout(Constraints::loose(Size::new(800., 600.)))
        .unwrap();
    let snapshot = details(&tree, root);
    assert_eq!(value(&snapshot, "columnCount"), &DebugValue::Uint(5));
    assert_eq!(value(&snapshot, "rowCount"), &DebugValue::Uint(5));
    assert_eq!(value(&snapshot, "cellCount"), &DebugValue::Uint(1));
    assert_eq!(snapshot.state.size, Some([40., 40.]));
}
