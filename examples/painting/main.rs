//! Vector painting: gradients with several stops, filled and stroked paths,
//! and icons that share their tessellation.

use incular::prelude::*;
use incular::widgets::internal::{PathView, icons};
use std::sync::Arc;
use ui::Ui;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

fn main() {
    let star = star();
    let mut options = WindowOptions::new("Painting");
    options.initial_logical_size = Size::new(800.0, 680.0);
    let app = Application::new_with_options(options, move |cx| {
        let ui = Ui::new(cx);
        ui.page(
            "Painting",
            "Gradients, paths and icons drawn by the GPU at any scale.",
            [
                gradient(&ui),
                ui.pair(shapes(&ui, &star), vector_icons(&ui)),
            ],
        )
    })
    .expect("valid painting application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native painting application");
}

fn gradient(ui: &Ui) -> Widget {
    ui.section(
        "Linear gradient",
        "Five stops from rose to blue.",
        LayoutBuilder::new(|_, space| {
            DecoratedBox::new(SizedBox::new().height(72.0))
                .background(spectrum(space.max_width()))
                .radius(8.0)
                .into()
        }),
    )
}

fn shapes(ui: &Ui, star: &Arc<Path>) -> Widget {
    let radial = RadialGradient {
        center: Offset::new(46.0, 46.0),
        radius: 46.0,
        stops: stops(&[
            (0.0, Color::rgba(190, 210, 255, 255)),
            (0.45, Color::rgba(92, 138, 246, 255)),
            (1.0, Color::rgba(28, 62, 158, 255)),
        ]),
        tile_mode: Default::default(),
        focal: None,
        focal_radius: 0.0,
    };
    let size = Size::new(92.0, 92.0);
    ui.section(
        "Shapes",
        "A radial gradient, a filled and stroked path, and a path with a gradient.",
        Wrap::new([
            DecoratedBox::new(SizedBox::from_size(size))
                .background(radial)
                .radius(46.0)
                .into(),
            PathView::new(star.clone())
                .fill(Color::rgba(250, 196, 72, 255))
                .stroke(
                    Color::rgba(168, 94, 6, 255),
                    Stroke {
                        width: 3.0,
                        join: LineJoin::Round,
                        ..Stroke::default()
                    },
                )
                .size(size)
                .into(),
            Widget::from(PathView::new(star.clone()).fill(spectrum(92.0)).size(size)),
        ])
        .spacing(16.0)
        .run_spacing(16.0),
    )
}

fn vector_icons(ui: &Ui) -> Widget {
    let icons: [(_, Brush); 4] = [
        (icons::check(), ui.colors.tertiary.into()),
        (icons::close(), ui.colors.error.into()),
        (icons::plus(), spectrum(40.0).into()),
        (icons::chevron_right(), ui.colors.on_surface.into()),
    ];
    ui.section(
        "Icons",
        "Paths too: any brush colors them, and equal ones share their mesh.",
        Wrap::new(icons.map(|(path, brush)| Icon::new(path).size(40.0).brush(brush)))
            .spacing(24.0)
            .run_spacing(16.0),
    )
}

fn stops(colors: &[(f32, Color)]) -> GradientStops {
    GradientStops::new(
        colors
            .iter()
            .map(|&(offset, color)| GradientStop { offset, color })
            .collect(),
    )
}

fn spectrum(width: f32) -> LinearGradient {
    LinearGradient {
        start: Offset::ZERO,
        end: Offset::new(width, 0.0),
        stops: stops(&[
            (0.0, Color::rgba(225, 72, 104, 255)),
            (0.25, Color::rgba(240, 160, 64, 255)),
            (0.5, Color::rgba(64, 176, 120, 255)),
            (0.75, Color::rgba(38, 160, 190, 255)),
            (1.0, Color::rgba(56, 104, 232, 255)),
        ]),
        tile_mode: Default::default(),
    }
}

/// A five-pointed star in a box of 100 x 92.
fn star() -> Arc<Path> {
    let points = [
        (50.0, 0.0),
        (61.0, 35.0),
        (98.0, 35.0),
        (68.0, 56.0),
        (79.0, 92.0),
        (50.0, 70.0),
        (21.0, 92.0),
        (32.0, 56.0),
        (2.0, 35.0),
        (39.0, 35.0),
    ]
    .map(|(x, y)| Offset::new(x, y));
    let mut path = Path::builder();
    path.move_to(points[0]);
    for &point in &points[1..] {
        path.line_to(point);
    }
    path.close();
    Arc::new(path.build())
}
