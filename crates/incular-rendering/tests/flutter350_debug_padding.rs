use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::{Brush, Canvas, FillRule, PaintCommand, debug_paint_padding};

fn rect(left: f32, top: f32, right: f32, bottom: f32) -> Rect {
    Rect::from_origin_size(
        Offset::new(left, top),
        Size::new(right - left, bottom - top),
    )
}

#[test]
fn absent_and_empty_inner_areas_use_only_the_outer_gray_rectangle() {
    let outer = rect(10., 10., 20., 20.);
    for inner in [
        None,
        Some(rect(15., 15., 15., 15.)),
        Some(rect(12., 15., 18., 15.)),
        Some(rect(15., 12., 15., 18.)),
    ] {
        let mut canvas = Canvas::default();
        debug_paint_padding(&mut canvas, outer, inner);
        let paint = canvas.finish();
        if cfg!(debug_assertions) {
            assert!(
                matches!(paint.commands(), [PaintCommand::Rect { rect, color }]
                if *rect == outer && *color == Color::rgba(0x90, 0x90, 0x90, 0x90))
            );
        } else {
            assert!(paint.is_empty());
        }
    }
}

#[test]
fn padding_and_its_two_pixel_outline_leave_a_real_even_odd_hole() {
    let outer = rect(10., 10., 20., 20.);
    for (inner, expected_outline) in [
        (rect(11., 11., 19., 19.), outer),
        (rect(14., 14., 16., 16.), rect(12., 12., 18., 18.)),
    ] {
        let mut canvas = Canvas::default();
        debug_paint_padding(&mut canvas, outer, Some(inner));
        let paint = canvas.finish();
        if !cfg!(debug_assertions) {
            assert!(paint.is_empty());
            continue;
        }
        let [
            PaintCommand::FillPath {
                path: fill,
                brush: Brush::Solid(fill_color),
                fill_rule,
            },
            PaintCommand::FillPath {
                path: outline,
                brush: Brush::Solid(line_color),
                fill_rule: outline_rule,
            },
        ] = paint.commands()
        else {
            panic!("expected two real filled paths, got {:?}", paint.commands());
        };
        assert_eq!(*fill_rule, FillRule::EvenOdd);
        assert_eq!(*outline_rule, FillRule::EvenOdd);
        assert_eq!(*fill_color, Color::rgba(0, 0x90, 0xff, 0x90));
        assert_eq!(*line_color, Color::rgba(0, 0x90, 0xff, 0xff));
        assert_eq!(fill.bounds(), Some(outer));
        assert_eq!(outline.bounds(), Some(expected_outline));
        for (point, filled, outlined) in [
            (Offset::new(0., 0.), false, false),
            (Offset::new(15., 15.), false, false),
            (Offset::new(10.5, 15.), true, expected_outline == outer),
        ] {
            assert_eq!(fill.contains(point, *fill_rule), filled);
            assert_eq!(outline.contains(point, *outline_rule), outlined);
        }
        if expected_outline != outer {
            assert!(outline.contains(Offset::new(12.5, 15.), *outline_rule));
        }
    }
}
