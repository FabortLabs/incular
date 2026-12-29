//! Four small pictures drawn with `Canvas` and shown by `CustomPaint`: clips,
//! images, gradients, paths and transforms, without a widget for any of them.

use incular::core::{Rect, Transform};
use incular::prelude::*;
use std::sync::Arc;
use ui::Ui;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

/// Every picture has this size.
const PICTURE: Size = Size {
    width: 300.0,
    height: 180.0,
};

fn main() {
    // A display list is recorded once and replayed on every repaint.
    let pictures = [
        (
            "Clip and image",
            "An 8 × 8 image, enlarged without smoothing inside a rounded clip.",
            clipped_image(),
        ),
        (
            "Gradient and border",
            "One rounded rectangle, filled and outlined.",
            gradient_panel(),
        ),
        (
            "Paths",
            "Two curves with a radial fill and a round stroke.",
            petals(),
        ),
        (
            "Transforms",
            "The same square, moved, turned and scaled down each time.",
            spiral(),
        ),
    ];

    let mut options = WindowOptions::new("Canvas");
    options.initial_logical_size = Size::new(800.0, 820.0);
    let app = Application::new_with_options(options, move |cx| {
        let ui = Ui::new(cx);
        let [clip, gradient, paths, transforms] = pictures.clone().map(|(title, note, list)| {
            let picture = FittedBox::new(RepaintBoundary::new(CustomPaint::new(PICTURE, list)));
            ui.section(
                title,
                note,
                AspectRatio::new(PICTURE.width / PICTURE.height, picture),
            )
        });
        ui.page(
            "Canvas",
            "Commands recorded into a display list and painted as one widget.",
            [ui.pair(clip, gradient), ui.pair(paths, transforms)],
        )
    })
    .expect("valid canvas application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native canvas application");
}

fn clipped_image() -> DisplayList {
    let bounds = Rect::from_origin_size(Offset::ZERO, PICTURE);
    let mut canvas = Canvas::default();
    canvas.save_clip_rrect(RRect::uniform(bounds, 8.0));
    canvas.image_with_sampling(
        pixel_art(),
        rect(0.0, 0.0, 8.0, 8.0),
        // Wider than the clip, which cuts off what is above and below it.
        rect(0.0, -60.0, 300.0, 300.0),
        ImageSampling::Nearest,
    );
    canvas.restore();
    canvas.finish()
}

fn gradient_panel() -> DisplayList {
    let panel = RRect::uniform(rect(1.0, 1.0, 298.0, 178.0), 8.0);
    let mut canvas = Canvas::default();
    canvas.rrect(
        panel,
        LinearGradient {
            start: Offset::ZERO,
            end: Offset::new(PICTURE.width, PICTURE.height),
            stops: stops(&[
                (0.0, Color::rgba(56, 104, 232, 255)),
                (0.55, Color::rgba(38, 150, 190, 255)),
                (1.0, Color::rgba(56, 176, 128, 255)),
            ]),
            tile_mode: Default::default(),
        },
    );
    canvas.border(panel, RenderBorder::new(2.0, ui::fade(Color::WHITE, 140)));
    canvas.finish()
}

fn petals() -> DisplayList {
    let mut petal = Path::builder();
    petal
        .move_to(Offset::new(-82.0, 0.0))
        .quadratic_to(Offset::new(0.0, -84.0), Offset::new(82.0, 0.0))
        .quadratic_to(Offset::new(0.0, 84.0), Offset::new(-82.0, 0.0))
        .close();
    let petal = Arc::new(petal.build());

    let mut canvas = Canvas::default();
    canvas.save_transform(Transform::translation(Offset::new(150.0, 90.0)));
    for angle in [0.0, std::f32::consts::FRAC_PI_2] {
        canvas.save_transform(Transform::rotation(angle));
        canvas.fill_path(
            petal.clone(),
            RadialGradient {
                center: Offset::ZERO,
                radius: 82.0,
                stops: stops(&[
                    (0.0, Color::rgba(255, 226, 150, 255)),
                    (0.5, Color::rgba(240, 150, 80, 255)),
                    (1.0, Color::rgba(214, 72, 104, 255)),
                ]),
                tile_mode: Default::default(),
                focal: None,
                focal_radius: 0.0,
            },
            FillRule::NonZero,
        );
        canvas.stroke_path(
            petal.clone(),
            Color::rgba(150, 40, 72, 255),
            Stroke {
                width: 2.0,
                cap: LineCap::Round,
                join: LineJoin::Round,
                ..Stroke::default()
            },
        );
        canvas.restore();
    }
    canvas.restore();
    canvas.finish()
}

fn spiral() -> DisplayList {
    let (inner, outer) = (Color::rgba(150, 190, 255, 255), ui::BLUE);
    let steps = 14;
    let mut canvas = Canvas::default();
    canvas.save_transform(Transform::translation(Offset::new(150.0, 90.0)));
    for step in 0..steps {
        let side = 136.0 * 0.86_f32.powi(step);
        canvas.save_transform(Transform::rotation(step as f32 * 0.16));
        canvas.rrect(
            RRect::uniform(rect(-side / 2.0, -side / 2.0, side, side), side * 0.08),
            outer.lerp(&inner, step as f32 / (steps - 1) as f32),
        );
        canvas.restore();
    }
    canvas.restore();
    canvas.finish()
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(width, height))
}

fn stops(colors: &[(f32, Color)]) -> GradientStops {
    GradientStops::new(
        colors
            .iter()
            .map(|&(offset, color)| GradientStop { offset, color })
            .collect(),
    )
}

/// Eight by eight pixels: a diagonal wave in the accent colors.
fn pixel_art() -> ImageHandle {
    let shades = [
        [24, 34, 68, 255],
        [40, 72, 150, 255],
        [56, 104, 232, 255],
        [118, 160, 250, 255],
        [240, 190, 90, 255],
    ];
    let pixels = (0..64_usize)
        .flat_map(|index| {
            let (x, y) = (index % 8, index / 8);
            shades[(x + y * 2 + x * y / 3) % shades.len()]
        })
        .collect::<Vec<u8>>();
    ImageHandle::from_rgba8(8, 8, pixels).expect("64 pixels")
}
