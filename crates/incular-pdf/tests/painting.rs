use super::support::{canvas, has_images, unpacked, use_inter, widget};
use incular_core::{Color, Offset, Rect, Size};
use incular_image::ImageHandle;
use incular_rendering::{
    BlendMode, Brush, CanvasImagePaint, CanvasLayerPaint, ColorFilter, GradientStops, ImageFilter,
    LinearGradient, Paint, RRect, SweepGradient, TileMode,
};
use incular_widgets::{ColorFiltered, Container, ImageFiltered, Opacity, Text, Transform};
use std::sync::Arc;

const RED: Color = Color::rgba(200, 30, 30, 255);

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(width, height))
}

fn stops() -> GradientStops {
    GradientStops::even(&[RED, Color::rgba(30, 30, 200, 255)])
}

/// The character codes that the file's fonts give their glyphs.
fn characters(text: &str) -> String {
    let pdf = widget(Text::new(text.to_owned()));
    assert!(!has_images(&pdf), "text is not a picture");
    let unpacked = unpacked(&pdf);
    let mut found = String::new();
    for block in unpacked.split("beginbfchar").skip(1) {
        let block = block.split("endbfchar").next().unwrap_or_default();
        for line in block.lines() {
            let Some(code) = line.split_whitespace().nth(1) else {
                continue;
            };
            let code = code.trim_matches(['<', '>']);
            let units: Vec<u16> = (0..code.len() / 4)
                .filter_map(|at| u16::from_str_radix(&code[at * 4..at * 4 + 4], 16).ok())
                .collect();
            found.push_str(&String::from_utf16_lossy(&units));
        }
    }
    found
}

#[test]
fn text_keeps_its_characters() {
    use_inter();
    for text in ["Hello", "Grüße", "Ελληνικά", "Кириллица", "a — b"] {
        let found = characters(text);
        for character in text.chars() {
            assert!(
                found.contains(character),
                "{character} of {text} in {found}"
            );
        }
        assert!(!found.contains('\u{fffd}'), "{text}: {found}");
    }
}

#[test]
fn text_stays_text_when_it_is_turned_faded_or_recolored() {
    use_inter();
    let text = || Text::new("Text");
    for pdf in [
        widget(Transform::rotation(0.3, text())),
        widget(Opacity::new(0.5, text())),
        widget(ColorFiltered::new(ColorFilter::grayscale(1.), text())),
        widget(Container::new().color(RED).child(text())),
    ] {
        assert!(unpacked(&pdf).contains("/ToUnicode"));
        assert!(!has_images(&pdf));
    }
}

#[test]
fn a_filter_changes_the_colors_themselves() {
    let red = canvas(|canvas| canvas.rect(rect(0., 0., 10., 10.), Color::rgba(255, 0, 0, 255)));
    assert!(unpacked(&red).contains("1 0 0 rg"));
    let inverted = canvas(|canvas| {
        canvas.save_layer(
            None,
            CanvasLayerPaint {
                color_filter: Some(ColorFilter::invert(1.)),
                ..CanvasLayerPaint::default()
            },
        );
        canvas.rect(rect(0., 0., 10., 10.), Color::rgba(255, 0, 0, 255));
        canvas.restore();
    });
    assert!(unpacked(&inverted).contains("0 1 1 rg"));
    assert!(!has_images(&inverted));
}

#[test]
fn shapes_and_gradients_stay_shapes() {
    let pdf = canvas(|canvas| {
        let gradient = LinearGradient::new(Offset::ZERO, Offset::new(100., 0.), stops());
        let paint = Paint::new().brush(Brush::LinearGradient(Arc::new(gradient)));
        canvas.draw_rrect(RRect::uniform(rect(0., 0., 100., 50.), 8.), &paint);
        canvas.draw_circle(
            Offset::new(50., 100.),
            20.,
            &Paint::new().color(RED).stroke().stroke_width(3.),
        );
    });
    assert!(!has_images(&pdf));
    assert!(unpacked(&pdf).contains("/ShadingType"));
}

#[test]
fn what_pdf_cannot_say_is_a_picture() {
    use_inter();
    let blur = ImageFiltered::new(ImageFilter::blur(3., 3.), Text::new("Blur"));
    assert!(has_images(&widget(blur.expect("blur is supported"))));
    let sweep = SweepGradient::new(Offset::new(50., 50.), 0., stops());
    let decal = LinearGradient {
        tile_mode: TileMode::Decal,
        ..LinearGradient::new(Offset::ZERO, Offset::new(50., 0.), stops())
    };
    for brush in [
        Brush::SweepGradient(Arc::new(sweep)),
        Brush::LinearGradient(Arc::new(decal)),
    ] {
        let paint = Paint::new().brush(brush);
        assert!(has_images(&canvas(|canvas| {
            canvas.draw_rect(rect(0., 0., 100., 100.), &paint);
        })));
    }
}

#[test]
fn blend_modes_are_named_where_pdf_has_them() {
    let blended = |blend_mode| {
        canvas(|canvas| {
            canvas.rect(rect(0., 0., 50., 50.), RED);
            canvas.save_layer(
                None,
                CanvasLayerPaint {
                    blend_mode,
                    ..CanvasLayerPaint::default()
                },
            );
            canvas.rect(rect(25., 25., 50., 50.), Color::rgba(30, 200, 30, 255));
            canvas.restore();
        })
    };
    let multiply = blended(BlendMode::Multiply);
    assert!(unpacked(&multiply).contains("/BM/Multiply"));
    assert!(!has_images(&multiply));
    assert!(has_images(&blended(BlendMode::DstOut)));
    assert!(!has_images(&blended(BlendMode::Dst)));
}

#[test]
fn an_image_is_written_once_and_no_finer_than_paper_shows() {
    let draw = |size: u32, copies: usize| {
        let pixels: Vec<u8> = (0..size * size)
            .flat_map(|at| [(at * 7) as u8, (at / size * 5) as u8, (at * 13) as u8, 255])
            .collect();
        let image = ImageHandle::from_rgba8(size, size, pixels).expect("the pixels fit");
        canvas(|canvas| {
            for copy in 0..copies {
                canvas.draw_image_rect(
                    image.clone(),
                    rect(0., 0., size as f32, size as f32),
                    rect(0., 30. * copy as f32, 25., 25.),
                    CanvasImagePaint {
                        sampling: incular_rendering::ImageSampling::Linear,
                        ..CanvasImagePaint::default()
                    },
                );
            }
        })
    };
    assert!(unpacked(&draw(64, 1)).contains("/Width 64"));
    assert_eq!(unpacked(&draw(64, 4)).matches("/Width 64").count(), 1);
    // 25 logical pixels are 78 dots at 300 to the inch.
    assert!(unpacked(&draw(400, 1)).contains("/Width 80"));
}

#[test]
fn unbalanced_and_empty_drawings_are_harmless() {
    let pdf = canvas(|canvas| {
        canvas.save_clip(rect(0., 0., 0., 0.));
        canvas.rect(rect(0., 0., 10., 10.), RED);
        canvas.restore();
        canvas.rect(rect(5., 5., 0., 0.), RED);
        canvas.save_transform(incular_core::Transform::scale(0.));
        canvas.rect(rect(0., 0., 10., 10.), RED);
        canvas.restore();
    });
    assert_eq!(pdf.page_count(), 1);
}
