use incular_config::Constraints;
use incular_core::Size;
use incular_text::{TextStyle, register_application_font_as};
use incular_widgets::{
    SizedBox, Table, TableColumnWidth, Text, TextDirection, Widget,
    internal::{Key, WidgetTree},
};

#[test]
fn shrinking_tables_keep_minimum_width_and_reflow_the_actual_text() {
    const FAMILY: &str = "FlutterTest table intrinsic widths";
    let Some(font) = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH") else {
        return;
    };
    register_application_font_as(FAMILY, std::fs::read(font).unwrap());
    let first = Key::Value(201);
    let second = Key::Value(202);
    let cells = [
        Widget::from(
            Text::new("AAAA AAAA")
                .text_direction(TextDirection::Ltr)
                .style(TextStyle::new().font_family(FAMILY).font_size(14.)),
        )
        .with_key(first.clone()),
        Widget::from(SizedBox::shrink().height(10.)).with_key(second.clone()),
    ];
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            Table::new(2, cells)
                .text_direction(TextDirection::Ltr)
                .default_column_width(TableColumnWidth::Intrinsic)
                .column_width(1, TableColumnWidth::Fixed(40.))
                .into(),
        )
        .unwrap();
    let render = tree.render_id(root).unwrap();
    let first = tree.element_with_key(&first).unwrap();
    let second = tree.element_with_key(&second).unwrap();
    for (width, a, b, height) in [
        (180., 133., 47., 14.),
        (120., 80., 40., 28.),
        (96., 56., 40., 28.),
        (80., 56., 40., 28.),
    ] {
        tree.layout(Constraints::new(width, width, 0., 600.))
            .unwrap();
        let _ = tree.paint();
        assert_eq!(
            tree.element_bounds(first).unwrap().size,
            Size::new(a, height),
            "text at table width {width}"
        );
        assert_eq!(tree.element_bounds(second).unwrap().size, Size::new(b, 10.));
        assert_eq!(tree.element_bounds(second).unwrap().origin.x, a);
        assert_eq!(
            tree.element_bounds(root).unwrap().size,
            Size::new(width, height)
        );
        for bound in [100., f32::INFINITY] {
            assert_eq!(tree.min_intrinsic_width(render, bound), Some(96.));
            assert_eq!(tree.max_intrinsic_width(render, bound), Some(166.));
        }
        assert_eq!(tree.min_intrinsic_height(render, width), Some(height));
        assert_eq!(tree.max_intrinsic_height(render, width), Some(height));
    }
}
