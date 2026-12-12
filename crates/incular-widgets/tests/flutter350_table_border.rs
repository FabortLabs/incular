//! Flutter 3.50 TableBorder construction, interpolation and paint order.
use std::{borrow::Cow, ptr};

use incular_config::EdgeInsets;
use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::{Brush, Canvas, FillRule, PaintCommand};
use incular_widgets::{BorderRadius, BorderSide, BorderStyle, Radius, TableBorder};

const BLUE: Color = Color::rgba(0, 0, 255, 255);
const RED: Color = Color::rgba(255, 0, 0, 255);
const GREEN: Color = Color::rgba(0, 255, 0, 255);

#[test]
fn identity_aware_interpolation_retains_radius_only_for_the_same_table_border() {
    assert!(TableBorder::lerp_ref(None, None, 0.).is_none());
    let empty = TableBorder::default();
    assert!(
        matches!(TableBorder::lerp_ref(Some(&empty), Some(&empty), 0.5), Some(Cow::Borrowed(value)) if ptr::eq(value, &empty))
    );

    let radius = BorderRadius::all(Radius::circular(8.));
    let square = TableBorder::symmetric(BorderSide::NONE, BorderSide::solid(BLUE, 2.));
    let rounded = square.border_radius(radius);
    let equal = std::hint::black_box(rounded);
    let same = TableBorder::lerp_ref(Some(&rounded), Some(&rounded), 0.5).unwrap();
    let separate = TableBorder::lerp_ref(Some(&rounded), Some(&equal), 0.5).unwrap();
    assert!(matches!(&same, Cow::Borrowed(value) if ptr::eq(*value, &rounded)));
    assert_eq!(same.border_radius, radius);
    assert_eq!(separate, Cow::Owned(square));

    let draw = |border: TableBorder| {
        let mut canvas = Canvas::default();
        let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(80., 50.));
        border.paint(&mut canvas, bounds, &[10.], &[12.]);
        canvas.finish()
    };
    let round = draw(*same);
    assert!(matches!(
        round.expanded().commands(),
        [PaintCommand::FillPath {
            brush: Brush::Solid(BLUE),
            fill_rule: FillRule::EvenOdd,
            ..
        }]
    ));
    assert_ne!(
        round.expanded().commands(),
        draw(*separate).expanded().commands()
    );
    assert_eq!(
        draw(*separate).expanded().commands(),
        draw(square).expanded().commands()
    );
    assert!(draw(empty).expanded().commands().is_empty());
}

#[test]
fn standard_constructors_and_dimensions_describe_all_six_sides() {
    let border = TableBorder {
        left: BorderSide::default(),
        right: BorderSide::solid(GREEN, 1.),
        vertical_inside: BorderSide::default(),
        ..TableBorder::default()
    };
    assert_eq!(border.top, BorderSide::NONE);
    assert_eq!(border.bottom, BorderSide::NONE);
    assert_eq!(border.horizontal_inside, BorderSide::NONE);
    assert_eq!(border.dimensions(), EdgeInsets::only(1., 0., 1., 0.));
    assert!(!border.is_uniform());
    let scaled = border.scale(2.);
    assert_eq!(scaled.right, BorderSide::solid(GREEN, 2.));
    assert_eq!(scaled.left, BorderSide::solid(Color::BLACK, 2.));
    assert_eq!(scaled.vertical_inside, scaled.left);

    let uniform = TableBorder::all(BorderSide::solid(BLUE, 2.));
    assert!(uniform.is_uniform());
    assert_eq!(uniform.dimensions(), EdgeInsets::all(2.));
    assert_eq!(
        uniform.scale(0.5),
        TableBorder::all(BorderSide::solid(BLUE, 1.))
    );
    let symmetric = TableBorder::symmetric(
        BorderSide::solid(Color::BLACK, 3.),
        BorderSide::solid(RED, 1.),
    );
    assert!(!symmetric.is_uniform());
    assert_eq!(symmetric.dimensions(), EdgeInsets::all(1.));
    assert_eq!(symmetric.vertical_inside.width, 3.);
    assert_eq!(symmetric.horizontal_inside.width, 3.);
    assert_eq!(
        symmetric.scale(0.),
        TableBorder::symmetric(
            BorderSide::NONE,
            BorderSide::new(RED, 0., BorderStyle::None)
        )
    );
}

#[test]
fn lerp_interpolates_each_side_and_supports_absent_endpoints() {
    let side = |width| BorderSide::solid(Color::rgba(0, 0, width as u8, 0), width);
    let a = TableBorder {
        top: side(1.),
        right: side(2.),
        bottom: side(3.),
        left: side(4.),
        horizontal_inside: side(5.),
        vertical_inside: side(6.),
        ..TableBorder::default()
    };
    let b = a.scale(2.);
    let c = a.scale(3.);
    assert_eq!(TableBorder::lerp(Some(a), Some(c), 0.5), Some(b));
    assert_eq!(TableBorder::lerp(Some(a), Some(b), 2.), Some(c));
    assert_eq!(TableBorder::lerp(Some(b), Some(c), -1.), Some(a));
    let fraction = TableBorder::lerp(Some(a), Some(c), 0.9195).unwrap();
    assert!(!fraction.is_uniform());
    assert_eq!(
        fraction.dimensions(),
        incular_core::Lerp::lerp(&a.dimensions(), &c.dimensions(), 0.9195)
    );
    assert_eq!(TableBorder::lerp(None, None, 0.5), None);
    assert_eq!(TableBorder::lerp(Some(a), Some(a), 0.5), Some(a));
    assert_eq!(TableBorder::lerp(Some(b), None, 0.5), Some(a));
    assert_eq!(TableBorder::lerp(None, Some(b), 0.5), Some(a));
}

#[test]
fn border_defaults_to_no_paint_then_draws_vertical_horizontal_and_outer_in_order() {
    let rect = Rect::from_origin_size(Offset::new(10., 20.), Size::new(80., 50.));
    let mut canvas = Canvas::default();
    TableBorder::default().paint(&mut canvas, rect, &[25.], &[40.]);
    assert!(canvas.finish().commands().is_empty());

    let border = TableBorder {
        top: BorderSide::solid(GREEN, 4.),
        horizontal_inside: BorderSide::solid(RED, 3.),
        vertical_inside: BorderSide::solid(BLUE, 2.),
        ..TableBorder::default()
    };
    let mut canvas = Canvas::default();
    border.paint(&mut canvas, rect, &[25.], &[40.]);
    let list = canvas.finish().expanded();
    let [vertical, horizontal, outside] = list.commands() else {
        panic!("{list:?}");
    };
    assert!(
        matches!(vertical, PaintCommand::StrokePath { path, brush: Brush::Solid(BLUE), stroke }
        if stroke.width == 2. && path.bounds().is_some_and(|bounds| bounds.origin == Offset::new(50., 20.)))
    );
    assert!(
        matches!(horizontal, PaintCommand::StrokePath { path, brush: Brush::Solid(RED), stroke }
        if stroke.width == 3. && path.bounds().is_some_and(|bounds| bounds.origin == Offset::new(10., 45.)))
    );
    assert!(matches!(
        outside,
        PaintCommand::FillPath {
            brush: Brush::Solid(GREEN),
            ..
        }
    ));
}

#[test]
fn same_color_nonuniform_outer_sides_can_paint_a_rounded_ring() {
    let border = TableBorder {
        top: BorderSide::solid(GREEN, 2.),
        right: BorderSide::solid(GREEN, 5.),
        bottom: BorderSide::solid(GREEN, 3.),
        left: BorderSide::solid(GREEN, 4.),
        ..TableBorder::default()
    }
    .border_radius(BorderRadius::all(Radius::circular(8.)));
    assert_eq!(
        border.border_radius,
        BorderRadius::all(Radius::circular(8.))
    );
    let mut canvas = Canvas::default();
    let rect = Rect::from_origin_size(Offset::ZERO, Size::new(80., 50.));
    border.paint(&mut canvas, rect, &[], &[]);
    assert!(matches!(
        canvas.finish().commands(),
        [PaintCommand::FillPath {
            brush: Brush::Solid(GREEN),
            fill_rule: FillRule::EvenOdd,
            ..
        }]
    ));
}

#[test]
fn retained_table_adds_only_explicit_strokes_over_cells_and_clears_them_on_removal() {
    use incular_config::{Constraints, TextDirection};
    use incular_widgets::{Table, TableColumnWidth, Widget, internal::WidgetTree};

    const CELL: Color = Color::rgba(40, 40, 40, 255);
    let scene = |direction, border| {
        let mut table = Table::new(
            2,
            (0..4).map(|i| Widget::box_(Size::new(20., if i < 2 { 20. } else { 10. }), CELL)),
        )
        .column_width(0, TableColumnWidth::Fixed(60.))
        .column_width(1, TableColumnWidth::Fixed(40.))
        .text_direction(direction);
        if let Some(border) = border {
            table = table.border(border);
        }
        Widget::from(table)
    };
    let explicit = TableBorder {
        vertical_inside: BorderSide::solid(BLUE, 2.),
        horizontal_inside: BorderSide::solid(RED, 3.),
        top: BorderSide::solid(GREEN, 4.),
        ..TableBorder::default()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(TextDirection::Ltr, None)).unwrap();
    let original = tree.render_id(root);
    let child = tree.children(root).unwrap()[0];
    let paint = |tree: &mut WidgetTree| {
        tree.layout(Constraints::tight(Size::new(100., 80.)))
            .unwrap();
        tree.paint()
    };
    let default = paint(&mut tree);
    assert!(default.expanded().commands().iter().all(|command| {
        !matches!(
            command,
            PaintCommand::StrokePath { .. } | PaintCommand::FillPath { .. }
        )
    }));

    for (direction, divider) in [(TextDirection::Ltr, 60.), (TextDirection::Rtl, 40.)] {
        tree.update(root, scene(direction, Some(explicit))).unwrap();
        let list = paint(&mut tree);
        let last_cell = list
            .expanded()
            .commands()
            .iter()
            .rposition(|op| matches!(op, PaintCommand::Rect { color: CELL, .. }))
            .unwrap();
        let first_line = list
            .expanded()
            .commands()
            .iter()
            .position(|op| matches!(op, PaintCommand::StrokePath { .. }))
            .unwrap();
        assert!(
            last_cell < first_line,
            "table border must overlay cell paint"
        );
        let lines: Vec<_> = list
            .expanded()
            .commands()
            .iter()
            .filter_map(|op| match op {
                PaintCommand::StrokePath {
                    brush: Brush::Solid(color),
                    path,
                    ..
                } => Some((*color, path.bounds().unwrap())),
                _ => None,
            })
            .collect();
        assert_eq!(
            lines,
            [
                (
                    BLUE,
                    Rect::from_origin_size(Offset::new(divider, 0.), Size::new(0., 30.))
                ),
                (
                    RED,
                    Rect::from_origin_size(Offset::new(0., 20.), Size::new(100., 0.))
                ),
            ]
        );
        assert_eq!(tree.render_id(root), original);
        assert_eq!(tree.children(root).unwrap()[0], child);
    }

    tree.update(
        root,
        scene(TextDirection::Rtl, Some(TableBorder::default())),
    )
    .unwrap();
    let list = paint(&mut tree);
    assert!(list.expanded().commands().iter().all(|op| !matches!(
        op,
        PaintCommand::StrokePath { .. } | PaintCommand::FillPath { .. }
    )));
}

#[test]
fn all_preserves_the_radius_and_paints_a_rounded_one_pixel_ring() {
    let radius = BorderRadius::all(Radius::circular(8.));
    let border = TableBorder::all(BorderSide::default()).border_radius(radius);
    assert_eq!(border.border_radius, radius);
    let rect = Rect::from_origin_size(Offset::ZERO, Size::new(80., 50.));
    let mut canvas = Canvas::default();
    border.paint(&mut canvas, rect, &[], &[]);
    let list = canvas.finish().expanded();
    let [
        PaintCommand::FillPath {
            path,
            brush: Brush::Solid(Color::BLACK),
            fill_rule,
        },
    ] = list.commands()
    else {
        panic!("expected a rounded ring, got {list:?}");
    };
    assert_eq!(*fill_rule, FillRule::EvenOdd);
    assert!(!path.contains(Offset::new(0.5, 0.5), *fill_rule));
    assert!(path.contains(Offset::new(40., 0.5), *fill_rule));
    assert!(!path.contains(Offset::new(40., 1.5), *fill_rule));
}

#[test]
fn different_inside_dividers_do_not_make_the_outer_edges_different() {
    let black = BorderSide::solid(Color::BLACK, 2.);
    let blue = BorderSide::solid(BLUE, 1.);
    let outer_uniform = TableBorder::symmetric(blue, black);
    assert!(!outer_uniform.is_uniform());
    assert_eq!(
        [
            outer_uniform.right,
            outer_uniform.bottom,
            outer_uniform.left
        ],
        [outer_uniform.top; 3]
    );
    let outer_nonuniform = TableBorder {
        right: BorderSide::solid(GREEN, 2.),
        ..TableBorder::all(black)
    };
    assert_ne!(outer_nonuniform.right, outer_nonuniform.top);

    let mut canvas = Canvas::default();
    outer_uniform
        .border_radius(BorderRadius::all(Radius::circular(8.)))
        .paint(
            &mut canvas,
            Rect::from_origin_size(Offset::ZERO, Size::new(80., 50.)),
            &[25.],
            &[40.],
        );
    let list = canvas.finish();
    assert!(matches!(
        list.expanded().commands(),
        [
            PaintCommand::StrokePath {
                brush: Brush::Solid(BLUE),
                ..
            },
            PaintCommand::StrokePath {
                brush: Brush::Solid(BLUE),
                ..
            },
            PaintCommand::FillPath {
                brush: Brush::Solid(Color::BLACK),
                fill_rule: FillRule::EvenOdd,
                ..
            },
        ]
    ));
}

#[test]
fn same_color_nonuniform_widths_keep_the_rounded_corners_and_independent_insets() {
    let radius = BorderRadius::all(Radius::circular(8.));
    let border = TableBorder {
        top: BorderSide::solid(BLUE, 3.),
        right: BorderSide::solid(BLUE, 1.),
        bottom: BorderSide::solid(BLUE, 2.),
        left: BorderSide::solid(BLUE, 1.5),
        border_radius: radius,
        ..TableBorder::default()
    };
    assert_ne!(border.top.width, border.bottom.width);
    assert_ne!(border.left.width, border.right.width);
    assert_eq!(
        [border.right.color, border.bottom.color, border.left.color],
        [border.top.color; 3]
    );
    assert_eq!(border.border_radius, radius);

    let mut canvas = Canvas::default();
    border.paint(
        &mut canvas,
        Rect::from_origin_size(Offset::ZERO, Size::new(80., 50.)),
        &[],
        &[],
    );
    let list = canvas.finish().expanded();
    let [
        PaintCommand::FillPath {
            path,
            brush: Brush::Solid(BLUE),
            fill_rule,
        },
    ] = list.commands()
    else {
        panic!("expected a single rounded ring, got {list:?}");
    };
    assert_eq!(*fill_rule, FillRule::EvenOdd);
    assert!(!path.contains(Offset::new(0.5, 0.5), *fill_rule));
    for (inside_stroke, outside_stroke) in [
        (Offset::new(40., 2.5), Offset::new(40., 3.5)),
        (Offset::new(79.5, 25.), Offset::new(78.5, 25.)),
        (Offset::new(40., 48.5), Offset::new(40., 47.5)),
        (Offset::new(1., 25.), Offset::new(2., 25.)),
    ] {
        assert!(
            path.contains(inside_stroke, *fill_rule),
            "{inside_stroke:?}"
        );
        assert!(
            !path.contains(outside_stroke, *fill_rule),
            "{outside_stroke:?}"
        );
    }
}

#[test]
fn table_border_value_hash_distinguishes_an_absent_edge_from_a_hairline() {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let hash = |value: TableBorder| {
        let mut state = DefaultHasher::new();
        value.hash(&mut state);
        state.finish()
    };
    let zero = TableBorder::default();
    let hairline = TableBorder {
        top: BorderSide::solid(Color::BLACK, 0.),
        ..zero
    };
    assert_ne!(zero, hairline);
    assert_ne!(hash(zero), hash(hairline));

    let rect = Rect::from_origin_size(Offset::ZERO, Size::new(80., 50.));
    let mut canvas = Canvas::default();
    zero.paint(&mut canvas, rect, &[], &[]);
    assert!(canvas.finish().commands().is_empty());
    let mut canvas = Canvas::default();
    hairline.paint(&mut canvas, rect, &[], &[]);
    let list = canvas.finish();
    assert!(matches!(
        list.expanded().commands(),
        [PaintCommand::StrokePath { stroke, brush: Brush::Solid(Color::BLACK), .. }]
            if stroke.width == 0.
    ));
}

#[test]
fn table_border_description_preserves_six_sides_and_the_corner_radius() {
    let zero = TableBorder::default();
    let none = "BorderSide(width: 0.0, style: none)";
    assert_eq!(
        zero.to_string(),
        format!("TableBorder({none}, {none}, {none}, {none}, {none}, {none}, BorderRadius.zero)")
    );
    let radius = BorderRadius::all(Radius::circular(8.));
    assert_eq!(
        TableBorder {
            top: BorderSide::default(),
            border_radius: radius,
            ..zero
        }
        .to_string(),
        format!(
            "TableBorder(BorderSide, {none}, {none}, {none}, {none}, {none}, BorderRadius.circular(8.0))"
        )
    );
    let radius = BorderRadius {
        top_left: Radius::elliptical(3., 4.),
        bottom_right: Radius::circular(8.),
        ..BorderRadius::ZERO
    };
    assert_eq!(
        radius.to_string(),
        "BorderRadius.only(topLeft: Radius.elliptical(3.0, 4.0), bottomRight: Radius.circular(8.0))"
    );
}
