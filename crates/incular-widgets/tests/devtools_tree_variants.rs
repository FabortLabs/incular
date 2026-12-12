//! Mounted inspector summaries for internal render additions.
#![cfg(feature = "devtools")]

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Size, time::Instant};
use incular_rendering::ImageFilter;
use incular_widgets::{
    BoxDecoration, ImageFiltered, SizedBox, Table, TableRow, Widget, internal::WidgetTree,
};

#[test]
fn decorated_table_rows_have_distinct_inspector_keys() {
    let row = || {
        TableRow::new([SizedBox::square(20.)]).decoration(BoxDecoration::new().color(Color::WHITE))
    };
    let table = Table::from_rows([row(), row()])
        .unwrap()
        .text_direction(TextDirection::Ltr);
    let mut tree = WidgetTree::new();
    let root = tree.mount(table.into()).unwrap();
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .unwrap();
    let (nodes, truncated) = tree.devtools_snapshot(root, true);
    let keys = nodes
        .iter()
        .filter_map(|node| node.key.as_deref())
        .collect::<Vec<_>>();
    assert!(!truncated);
    assert!(keys.contains(&"<table decoration 0>"), "{keys:?}");
    assert!(keys.contains(&"<table decoration 1>"), "{keys:?}");
}

#[test]
fn morphology_is_inspectable_without_removing_its_render_layer() {
    let child = Widget::box_(Size::new(50., 20.), Color::WHITE);
    let filter = ImageFiltered::new(ImageFilter::dilate(2., 3.), child).unwrap();
    let mut tree = WidgetTree::new();
    tree.mount(filter.into()).unwrap();
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let (layers, truncated) = tree.devtools_layer_nodes();
    assert!(!truncated);
    let layer = layers
        .iter()
        .find(|layer| layer.kind == "Morphology")
        .unwrap();
    assert!(layer.summary.contains("Dilate"));
    assert!(layer.summary.contains("radius_x: 2"));
    assert!(layer.summary.contains("radius_y: 3"));
    assert!(!layer.children.is_empty());
}
