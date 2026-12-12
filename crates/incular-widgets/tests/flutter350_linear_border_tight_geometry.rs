use incular_config::TextDirection;
use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::{Canvas, FillRule, PaintCommand};
use incular_widgets::{BorderSide, LinearBorder, LinearBorderEdge, ShapeBorder};

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(width, height))
}

#[test]
fn short_linear_borders_keep_signed_fill_paths_and_zero_height_hairlines() {
    let edge = Some(LinearBorderEdge::default());
    let border = LinearBorder {
        side: BorderSide::solid(Color::BLACK, 8.),
        start: edge,
        top: edge,
        bottom: edge,
        ..LinearBorder::NONE
    };
    for (direction, left) in [(TextDirection::Ltr, 0.), (TextDirection::Rtl, 22.)] {
        for (height, y, span) in [(10., -6., 6.), (16., 0., 0.), (18., 0., 2.)] {
            let mut canvas = Canvas::default();
            border.paint_with_direction(&mut canvas, rect(0., 0., 30., height), Some(direction));
            let paint = canvas.finish();
            let [
                vertical,
                PaintCommand::FillPath { path: top, .. },
                PaintCommand::FillPath { path: bottom, .. },
            ] = paint.commands()
            else {
                panic!("expected the start, top and bottom paths");
            };
            let expected = rect(left, y, 8., span);
            match vertical {
                PaintCommand::FillPath {
                    path, fill_rule, ..
                } if span > 0. => {
                    assert_eq!(*fill_rule, FillRule::NonZero);
                    assert_eq!(path.tight_bounds(), Some(expected));
                    assert!(path.contains(Offset::new(left + 4., y + span / 2.), *fill_rule));
                    assert!(!path.contains(Offset::new(15., y + span / 2.), *fill_rule));
                }
                PaintCommand::StrokePath { path, stroke, .. } if span == 0. => {
                    assert_eq!(stroke.width, 0.);
                    assert_eq!(path.tight_bounds(), Some(expected));
                }
                _ => panic!("unexpected start edge at {height}: {vertical:?}"),
            }
            assert_eq!(top.tight_bounds(), Some(rect(0., 0., 30., 8.)));
            assert_eq!(bottom.tight_bounds(), Some(rect(0., height - 8., 30., 8.)));
        }
    }
}
