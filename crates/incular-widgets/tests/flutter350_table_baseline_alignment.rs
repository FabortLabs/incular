use incular_config::Constraints;
use incular_core::{Offset, Size};
use incular_text::{TextBaseline, TextStyle, register_application_font_as};
use incular_widgets::{
    Baseline, SizedBox, Table, TableCellVerticalAlignment, TableColumnWidth, Text, TextDirection,
    Widget,
    internal::{Key, WidgetTree},
};

#[test]
fn asking_for_default_baseline_alignment_without_a_text_baseline_is_rejected() {
    let mut tree = WidgetTree::new();
    let error = tree
        .mount(
            Table::default()
                .default_vertical_alignment(TableCellVerticalAlignment::Baseline)
                .into(),
        )
        .expect_err("baseline alignment requires a text baseline");
    assert!(error.to_string().contains("baseline"));
    assert_eq!(tree.element_count(), 0);
}

#[test]
fn table_rows_match_positions_for_cells_with_and_without_real_baselines() {
    const FAMILY: &str = "FlutterTest baseline table font";
    let Some(path) = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH") else {
        return;
    };
    register_application_font_as(FAMILY, std::fs::read(path).unwrap());
    let text = |value, size| {
        Text::new(value)
            .text_direction(TextDirection::Ltr)
            .style(TextStyle::new().font_family(FAMILY).font_size(size))
    };
    let cells = [
        Widget::from(Baseline::new(12., text("a", 20.))).with_key(Key::Value(1)),
        Widget::from(Baseline::new(20., text("b", 14.))).with_key(Key::Value(2)),
        Widget::from(SizedBox::shrink().height(18.)).with_key(Key::Value(3)),
        Widget::from(SizedBox::shrink().height(12.)).with_key(Key::Value(4)),
        SizedBox::shrink().into(),
        SizedBox::shrink().into(),
    ];
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            Table::new(3, cells)
                .text_direction(TextDirection::Ltr)
                .default_column_width(TableColumnWidth::Fixed(40.))
                .default_vertical_alignment(TableCellVerticalAlignment::Baseline)
                .text_baseline(TextBaseline::Alphabetic)
                .into(),
        )
        .unwrap();
    tree.layout(Constraints::loose(Size::new(800., 600.)))
        .unwrap();
    let origin = |key| {
        let id = tree.element_with_key(&Key::Value(key)).unwrap();
        tree.element_bounds(id).unwrap().origin
    };
    for (key, wanted) in [
        (1, Offset::new(0., 8.)),
        (2, Offset::new(40., 0.)),
        (3, Offset::new(80., 20.)),
        (4, Offset::new(0., 25.)),
    ] {
        let actual = origin(key);
        assert!(
            (actual.x - wanted.x).abs() < 0.0001 && (actual.y - wanted.y).abs() < 0.0001,
            "{key}: {actual:?} != {wanted:?}"
        );
    }
    let bounds = tree.element_bounds(root).unwrap();
    assert!(
        (bounds.size.width - 120.).abs() < 0.0001 && (bounds.size.height - 37.).abs() < 0.0001,
        "{bounds:?}"
    );
    assert_eq!(tree.baseline(tree.render_id(root).unwrap()), Some(20.));
}
