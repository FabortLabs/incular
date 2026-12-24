//! Flutter 3.50.0 Table direction and row shape observations.
use incular_config::Constraints;
use incular_core::Size;
use incular_widgets::{
    Center, Directionality, SizedBox, Table, TableColumnWidth, TableRow, TableRowLengthError, Text,
    TextDirection, Widget,
    internal::{Key, WidgetTree},
};

const HOST: Size = Size {
    width: 800.,
    height: 600.,
};
fn compare_columns(direction: TextDirection) {
    let columns =
        (0u64..9).map(|i| Widget::from(Text::new(format!("cell {i}"))).with_key(Key::Value(i)));
    let table = Table::new(3, columns)
        .column_width(0, TableColumnWidth::Fixed(100.))
        .column_width(1, TableColumnWidth::Fixed(110.))
        .column_width(2, TableColumnWidth::Fixed(125.))
        .default_column_width(TableColumnWidth::Fixed(333.));
    let mut tree = WidgetTree::new();
    let wrapper = Center::new(Widget::from(table).with_key(Key::Value(90)));
    tree.mount(Directionality::new(direction, wrapper).into())
        .unwrap();
    tree.layout(Constraints::tight(HOST)).unwrap();
    let rect = |id| {
        tree.element_bounds(tree.element_with_key(&Key::Value(id)).unwrap())
            .unwrap()
    };
    let full = rect(90);
    assert_eq!(full.size.width, 335.);
    let widths = [100., 110., 125.];
    let expected = if direction == TextDirection::Ltr {
        [0., 100., 210.]
    } else {
        [235., 125., 0.]
    };
    let mut observed = Vec::new();
    for row in 0u64..3 {
        for (col, &width) in widths.iter().enumerate() {
            let cell = rect(3 * row + col as u64);
            assert_eq!(cell.size.width, width);
            observed.push(cell.origin.x - full.origin.x);
        }
    }
    assert_eq!(observed, expected.repeat(3));
}
#[test]
fn fixed_column_widths_and_offsets_ltr_match() {
    compare_columns(TextDirection::Ltr);
}
#[test]
fn rtl_starts_fixed_columns_at_the_right_edge() {
    compare_columns(TextDirection::Rtl);
}

#[test]
fn explicit_table_rejects_a_partly_filled_final_row() {
    let error = Table::from_rows([
        TableRow::new([SizedBox::square(20.), SizedBox::square(20.)]),
        TableRow::new([SizedBox::square(20.)]),
    ])
    .unwrap_err();
    assert_eq!(
        error,
        TableRowLengthError {
            row: 1,
            expected: 2,
            actual: 1
        }
    );
    assert!(
        error
            .to_string()
            .contains("Table contains irregular row lengths.")
    );
}

#[test]
fn explicit_table_rejects_an_empty_row_after_a_nonempty_row() {
    // The original :800 uses a cell containing text followed by an
    // explicitly empty second TableRow, not just a missing flat cell.
    assert_eq!(
        Table::from_rows([TableRow::new([Text::new("Some Text")]), TableRow::default()])
            .unwrap_err(),
        TableRowLengthError {
            row: 1,
            expected: 1,
            actual: 0
        },
    );
    assert_eq!(
        Table::from_rows([TableRow::default(), TableRow::new([Text::new("Some Text")])])
            .unwrap_err(),
        TableRowLengthError {
            row: 1,
            expected: 0,
            actual: 1
        },
    );
}

#[test]
fn empty_explicit_rows_report_the_missing_cell_but_a_text_cell_mounts() {
    let table = Table::from_rows([TableRow::new([Text::new("A")])]).unwrap();
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(Directionality::new(TextDirection::Ltr, table).into())
        .unwrap();
    tree.layout(Constraints::tight(HOST)).unwrap();
    let table = tree.children(root).unwrap()[0];
    let cells = tree.children(table).unwrap();
    assert_eq!(cells.len(), 1);
    assert!(tree.element_bounds(cells[0]).unwrap().size.height > 0.);

    for rows in [
        vec![TableRow::default()],
        vec![TableRow::default(), TableRow::default()],
    ] {
        let error = Table::from_rows(rows).unwrap_err();
        assert_eq!(
            error,
            TableRowLengthError {
                row: 0,
                expected: 1,
                actual: 0
            }
        );
        assert_eq!(
            error.to_string(),
            concat!(
                "One or more TableRow have no children.\n",
                "Every TableRow in a Table must have at least one child, so there is no empty row.",
            )
        );
    }
}

#[test]
fn explicit_rows_keep_cell_order_and_empty_tables_are_valid() {
    let left = TableRow::new([SizedBox::square(20.), SizedBox::square(20.)]);
    let right = TableRow::builder()
        .children(vec![
            SizedBox::square(30.).into(),
            SizedBox::square(30.).into(),
        ])
        .build();
    let explicit = Table::from_rows([left.clone(), right.clone()]).unwrap();
    let flat = Table::new(2, left.children().iter().chain(right.children()).cloned());
    // Geometry agrees, but explicit rows own reconciliation scopes,
    // whereas flat tables retain their whole-list identity policy.
    assert_ne!(explicit, flat);
    assert_eq!(Table::from_rows([]).unwrap(), Table::default());
    for table in [explicit, flat] {
        let mut tree = WidgetTree::new();
        let root = tree
            .mount(Directionality::new(TextDirection::Ltr, table).into())
            .unwrap();
        tree.layout(Constraints::tight(HOST)).unwrap();
        let table = tree.children(root).unwrap()[0];
        let sizes: Vec<_> = tree
            .children(table)
            .unwrap()
            .iter()
            .map(|&cell| tree.element_bounds(cell).unwrap().size)
            .collect();
        assert_eq!(
            sizes,
            [
                Size::new(400., 20.),
                Size::new(400., 20.),
                Size::new(400., 30.),
                Size::new(400., 30.),
            ]
        );
    }
}

#[test]
fn flat_table_keeps_its_explicit_ragged_tail_extension() {
    let mut tree = WidgetTree::new();
    let table = Table::new(2, (0..3).map(|_| SizedBox::square(20.)));
    tree.mount(Directionality::new(TextDirection::Ltr, table).into())
        .unwrap();
    tree.layout(Constraints::tight(HOST)).unwrap();
}

#[test]
fn retained_columns_follow_ambient_direction_until_explicitly_overridden() {
    let make_table = || {
        Table::new(
            2,
            (0..2).map(|i| Widget::from(SizedBox::square(20.)).with_key(Key::Value(i))),
        )
        .column_width(0, TableColumnWidth::Fixed(56.))
        .column_width(1, TableColumnWidth::Fixed(33.))
    };
    let original = Widget::from(make_table()).with_key(Key::Value(90));
    let host = |direction, table| Directionality::new(direction, Center::new(table)).into();
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(host(TextDirection::Ltr, original.clone()))
        .unwrap();
    let lefts = |tree: &WidgetTree| {
        let rect = |key| {
            tree.element_bounds(tree.element_with_key(&Key::Value(key)).unwrap())
                .unwrap()
        };
        [
            rect(0).origin.x - rect(90).origin.x,
            rect(1).origin.x - rect(90).origin.x,
        ]
    };
    tree.layout(Constraints::tight(HOST)).unwrap();
    let first = tree.element_with_key(&Key::Value(0));
    assert_eq!(lefts(&tree), [0., 56.]);

    tree.update(root, host(TextDirection::Rtl, original))
        .unwrap();
    tree.layout(Constraints::tight(HOST)).unwrap();
    assert_eq!(lefts(&tree), [33., 0.]);
    assert_eq!(tree.element_with_key(&Key::Value(0)), first);

    let explicit =
        Widget::from(make_table().text_direction(TextDirection::Ltr)).with_key(Key::Value(90));
    tree.update(root, host(TextDirection::Rtl, explicit))
        .unwrap();
    tree.layout(Constraints::tight(HOST)).unwrap();
    assert_eq!(lefts(&tree), [0., 56.]);
    assert_eq!(tree.element_with_key(&Key::Value(0)), first);
}

#[test]
fn table_defaults_give_equal_text_cell_sizes_in_both_directions_without_strokes() {
    use incular_rendering::PaintCommand;

    for direction in [TextDirection::Ltr, TextDirection::Rtl] {
        let rows = [["AAAAAA", "B", "C"], ["D", "EEE", "F"], ["G", "H", "III"]]
            .into_iter()
            .enumerate()
            .map(|(row, labels)| {
                TableRow::new(labels.into_iter().enumerate().map(move |(column, label)| {
                    Widget::from(Text::new(label)).with_key(Key::Value((3 * row + column) as u64))
                }))
            });
        let table = Table::from_rows(rows).unwrap();
        let mut tree = WidgetTree::new();
        tree.mount(Directionality::new(direction, table).into())
            .unwrap();
        tree.layout(Constraints::tight(HOST)).unwrap();
        let boxes = [0, 3, 6, 1].map(|key| {
            let element = tree.element_with_key(&Key::Value(key)).unwrap();
            tree.render_size(tree.render_id(element).unwrap()).unwrap()
        });
        assert!(boxes[0].width > 260. && boxes[0].height > 0.);
        assert_eq!(boxes[0], boxes[1]);
        assert_eq!(boxes[0], boxes[2]);
        assert_eq!(boxes[0], boxes[3]);

        assert!(
            !tree
                .paint()
                .expanded()
                .commands()
                .iter()
                .any(|command| matches!(
                    command,
                    PaintCommand::Border { .. } | PaintCommand::StrokePath { .. }
                ))
        );
    }
}

#[test]
fn nested_table_and_text_are_each_exactly_one_render_level_apart() {
    let text_key = Key::Value(20);
    let inner_key = Key::Value(21);
    let outer_key = Key::Value(22);
    let text = Widget::from(Text::new("AAAAAA")).with_key(text_key.clone());
    let inner = Table::from_rows([TableRow::new([
        text,
        Text::new("B").into(),
        Text::new("C").into(),
    ])])
    .unwrap();
    let inner = Widget::from(inner).with_key(inner_key.clone());
    let outer = Table::from_rows([TableRow::new([inner])]).unwrap();
    let outer = Widget::from(outer).with_key(outer_key.clone());
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, outer).into())
        .unwrap();
    tree.layout(Constraints::tight(HOST)).unwrap();
    tree.verify_invariants().unwrap();
    let [outer, inner, text] = [outer_key, inner_key, text_key].map(|key| {
        tree.render_id(tree.element_with_key(&key).unwrap())
            .unwrap()
    });
    assert!(tree.paints_child(outer, inner));
    assert!(tree.paints_child(inner, text));
    assert!(!tree.paints_child(outer, text));
}
