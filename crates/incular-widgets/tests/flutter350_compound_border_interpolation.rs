use std::rc::Rc;

use incular_config::{EdgeInsets, TextDirection};
use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::{Brush, Canvas, PaintCommand};
use incular_widgets::{
    BeveledRectangleBorder, BorderRadius, BorderSide, CompoundBorder, RoundedRectangleBorder,
    ShapeBorder, StarBorder, lerp_shape_border,
};

const RED: Color = Color::rgba(255, 0, 0, 255);
const BLUE: Color = Color::rgba(0, 0, 255, 255);

fn layer(outside: f32, inside: f32) -> Rc<dyn ShapeBorder> {
    Rc::new(CompoundBorder::new(
        RoundedRectangleBorder::new(BorderSide::solid(BLUE, outside), BorderRadius::ZERO),
        StarBorder::new()
            .points(4.)
            .side(BorderSide::solid(RED, inside)),
    ))
}

#[test]
fn two_compound_borders_interpolate_their_retained_paint_layers() {
    let (a, b) = (layer(4., 2.), layer(12., 6.));
    let direction = Some(TextDirection::Ltr);
    for (t, total, inner) in [(0.25, 9., 3.), (0.75, 15., 5.)] {
        let border = lerp_shape_border(Some(&a), Some(&b), t).unwrap();
        assert_eq!(border.dimensions(direction), EdgeInsets::all(total));
        let mut canvas = Canvas::default();
        border.paint_with_direction(
            &mut canvas,
            Rect::from_origin_size(Offset::ZERO, Size::new(100., 80.)),
            direction,
        );
        let paint = canvas.finish();
        let red_strokes = paint
            .commands()
            .iter()
            .filter_map(|command| match command {
                PaintCommand::StrokePath {
                    brush: Brush::Solid(color),
                    stroke,
                    ..
                } if *color == RED => Some(stroke.width),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(red_strokes, [inner], "fraction {t}");
    }
}

#[test]
fn incompatible_incoming_layer_takes_outer_contour_and_extra_layer_scales() {
    let single: Rc<dyn ShapeBorder> = Rc::new(BeveledRectangleBorder::new(
        BorderSide::solid(Color::rgba(0, 128, 0, 255), 8.),
        BorderRadius::ZERO,
    ));
    let compound: Rc<dyn ShapeBorder> = Rc::new(CompoundBorder::new(
        StarBorder::new()
            .points(4.)
            .side(BorderSide::solid(RED, 4.)),
        RoundedRectangleBorder::new(BorderSide::solid(BLUE, 12.), BorderRadius::ZERO),
    ));
    let rect = Rect::from_origin_size(Offset::ZERO, Size::new(100., 80.));
    let direction = Some(TextDirection::Ltr);
    let incoming = lerp_shape_border(Some(&single), Some(&compound), 0.25).unwrap();
    let outgoing = lerp_shape_border(Some(&compound), Some(&single), 0.75).unwrap();
    for (border, touches_corner) in [(incoming, false), (outgoing, true)] {
        assert_eq!(border.dimensions(direction), EdgeInsets::all(10.));
        assert_eq!(
            border.hit_test(rect, Offset::new(1., 1.), direction),
            touches_corner
        );
        assert!(border.hit_test(rect, Offset::new(50., 40.), direction));
        let mut canvas = Canvas::default();
        border.paint_with_direction(&mut canvas, rect, direction);
        let paint = canvas.finish();
        let red_strokes = paint
            .commands()
            .iter()
            .filter_map(|command| match command {
                PaintCommand::StrokePath {
                    brush: Brush::Solid(color),
                    stroke,
                    ..
                } if *color == RED => Some(stroke.width),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(red_strokes, [1.]);
    }
}
