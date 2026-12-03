use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::{Canvas, FillRule, PaintCommand, Path};
use incular_widgets::{BorderSide, ShapeBorder, StarBorder};

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(width, height))
}

fn check_bounds(path: &Path, expected: Rect) {
    let bounds = path.tight_bounds().unwrap();
    for (actual, wanted) in [
        (bounds.origin.x, expected.origin.x),
        (bounds.origin.y, expected.origin.y),
        (bounds.size.width, expected.size.width),
        (bounds.size.height, expected.size.height),
    ] {
        assert!(
            (actual - wanted).abs() < 0.0001,
            "{bounds:?} vs {expected:?}"
        );
    }
    let center = expected.origin + Offset::new(expected.size.width / 2., expected.size.height / 2.);
    assert!(path.contains(center, FillRule::NonZero));
    assert!(!path.contains(expected.origin - Offset::new(1., 1.), FillRule::NonZero));
}

#[test]
fn star_outline_preserves_signed_inner_and_stroke_paths_at_tight_bounds() {
    let star = StarBorder::new()
        .points(4.)
        .squash(1.)
        .side(BorderSide::solid(Color::BLACK, 20.));
    for (source, inner, stroke) in [
        (
            rect(0., 0., 10., 10.),
            rect(-10., -10., 30., 30.),
            rect(0., 0., 10., 10.),
        ),
        (
            rect(0., 0., 30., 10.),
            rect(10., -10., 10., 30.),
            rect(10., 0., 10., 10.),
        ),
    ] {
        check_bounds(&star.inner_path(source), inner);
        let mut canvas = Canvas::default();
        star.paint(&mut canvas, source);
        let paint = canvas.finish();
        let [
            PaintCommand::StrokePath {
                path,
                stroke: settings,
                ..
            },
        ] = paint.commands()
        else {
            panic!("expected exactly one star stroke");
        };
        assert_eq!(settings.width, 20.);
        check_bounds(path, stroke);
    }
}
