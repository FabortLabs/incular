//! A colour glyph keeps its own colors under a gradient or stroked text
//! paint, while the letters beside it take the paint.

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Offset, Size, time::Instant};
use incular_rendering::{GradientStops, LinearGradient, Paint, PaintCommand, TileMode};
use incular_text::{TextStyle, register_application_font_as};
use incular_widgets::{Text, internal::WidgetTree};

const LETTERS: &str = "Colour Glyph Letters";
const COLOR: &str = "Colour Glyph Boxes";

/// The colors of the glyph runs and the number of outlines.
fn painted(family: &str, paint: Paint) -> (Vec<Color>, usize) {
    register_application_font_as(
        LETTERS,
        include_bytes!("../../../harness/flutter/fonts/Inter-Regular.ttf").to_vec(),
    );
    register_application_font_as(
        COLOR,
        crate::incular_wgpu::color_glyphs::layered_font()
            .bytes()
            .to_vec(),
    );
    let mut tree = WidgetTree::new();
    tree.mount(
        Text::new("AA")
            .text_direction(TextDirection::Ltr)
            .style(
                TextStyle::new()
                    .font_family(family)
                    .font_size(20.)
                    .try_foreground_paint(paint)
                    .unwrap(),
            )
            .into(),
    )
    .unwrap();
    tree.layout(Constraints::loose(Size::new(200., 60.)))
        .unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let list = tree.paint().expanded();
    let mut glyphs = Vec::new();
    let mut outlines = 0;
    for command in list.commands() {
        match command {
            PaintCommand::GlyphRun { color, .. } => glyphs.push(*color),
            PaintCommand::FillPath { .. } | PaintCommand::StrokePath { .. } => outlines += 1,
            _ => {}
        }
    }
    (glyphs, outlines)
}

#[test]
fn a_color_glyph_ignores_a_gradient_and_a_stroke() {
    let gradient = || {
        Paint::new().brush(LinearGradient {
            start: Offset::ZERO,
            end: Offset::new(40., 0.),
            stops: GradientStops::from_colors(&[Color::BLACK, Color::WHITE], None).unwrap(),
            tile_mode: TileMode::Clamp,
        })
    };
    let faded = Color::rgba(10, 20, 30, 128);
    let stroke = || Paint::new().color(faded).stroke_width(2.).stroke();

    let (glyphs, outlines) = painted(LETTERS, gradient());
    assert!(glyphs.is_empty() && outlines > 0);
    let (glyphs, outlines) = painted(LETTERS, stroke());
    assert!(glyphs.is_empty() && outlines > 0);

    let (glyphs, outlines) = painted(COLOR, gradient());
    assert_eq!((glyphs, outlines), (vec![Color::BLACK], 0));
    let (glyphs, outlines) = painted(COLOR, stroke());
    assert_eq!((glyphs, outlines), (vec![faded], 0));
}
