//! Images from the app's files, from encoded bytes and from generated pixels:
//! how they fit a box, and how they are enlarged. Every widget that shows a handle shares one
//! texture.

use incular::prelude::*;
use ui::Ui;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

/// An encoded 4 x 4 PNG, decoded before the renderer creates its texture.
const PNG: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 4, 0, 0, 0, 4, 8, 2, 0,
    0, 0, 38, 147, 9, 41, 0, 0, 0, 35, 73, 68, 65, 84, 120, 218, 99, 208, 78, 122, 28, 119, 102,
    223, 175, 35, 30, 15, 61, 50, 24, 224, 44, 160, 40, 3, 156, 5, 20, 101, 128, 179, 128, 162, 0,
    209, 182, 27, 189, 57, 31, 160, 54, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

fn main() {
    let encoded = ImageHandle::embedded(PNG).expect("valid embedded PNG");
    let landscape = landscape();
    let mut options = WindowOptions::new("Images");
    options.initial_logical_size = Size::new(800.0, 700.0);
    let app = Application::new_with_options(options, move |cx| {
        let ui = Ui::new(cx);
        let fits = [
            ("Contain", BoxFit::Contain),
            ("Cover", BoxFit::Cover),
            ("Fill", BoxFit::Fill),
        ]
        .map(|(name, fit)| {
            let image = Image::new(landscape.clone()).fit(fit);
            sample(&ui, name, image)
        });
        let samplings = [
            ("Linear", ImageSampling::Linear),
            ("Nearest", ImageSampling::Nearest),
        ]
        .map(|(name, sampling)| {
            let image = Image::new(encoded.clone())
                .fit(BoxFit::Fill)
                .sampling(sampling);
            sample(&ui, name, image)
        });
        ui.page(
            "Images",
            "One handle can appear many times and is uploaded once.",
            [
                ui.section(
                    "Files",
                    "A picture and a font that ship with the app. The label names the \
                     variant picked for this screen's pixel ratio.",
                    balloon(&ui),
                ),
                ui.section(
                    "Fit",
                    "The same generated 3 : 2 picture in three boxes.",
                    tiles(&ui, fits),
                ),
                ui.section(
                    "Sampling",
                    "A PNG of 4 × 4 pixels, enlarged with and without smoothing.",
                    tiles(&ui, samplings),
                ),
            ],
        )
    });
    let app = app.expect("build image app");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("run images example");
}

/// `[assets]` ships everything in `assets/`, and `[fonts]` in `Incular.toml`
/// names the family.
fn balloon(ui: &Ui) -> Widget {
    let picture = ProviderImage::new(AssetImage::new(asset!("assets/balloon.png")))
        .semantic_label("A hot-air balloon");
    let title = TextStyle::new()
        .font_family("Poster")
        .font_size(24.0)
        .color(ui.colors.on_surface);
    Row::new([
        SizedBox::new()
            .width(96.0)
            .height(96.0)
            .child(picture)
            .into(),
        Widget::from(Expanded::new(Text::new("Up, up and away").style(title))),
    ])
    .spacing(16.0)
    .into()
}

/// Samples in one row, or below each other on a phone.
fn tiles<const N: usize>(ui: &Ui, samples: [Widget; N]) -> Widget {
    if ui.compact {
        return ui.stack(samples);
    }
    Row::new(samples.map(Expanded::new)).spacing(16.0).into()
}

fn sample(ui: &Ui, name: &str, image: Image) -> Widget {
    let frame = Container::new()
        .height(120.0)
        .color(ui.colors.surface_container_high)
        .child(image);
    Column::new([
        ClipRRect::new(8.0, frame).into(),
        Widget::from(ui.muted(name)),
    ])
    .main_axis_size(MainAxisSize::Min)
    .cross_axis_alignment(CrossAxisAlignment::Stretch)
    .spacing(8.0)
    .into()
}

/// Hills under an evening sky, pixel by pixel.
fn landscape() -> ImageHandle {
    const WIDTH: u32 = 480;
    const HEIGHT: u32 = 320;
    let mut pixels = Vec::with_capacity((WIDTH * HEIGHT * 4) as usize);
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let (u, v) = (x as f32 / WIDTH as f32, y as f32 / HEIGHT as f32);
            let color = landscape_color(u, v);
            pixels.extend([color.red, color.green, color.blue, 255]);
        }
    }
    ImageHandle::from_rgba8(WIDTH, HEIGHT, pixels).expect("valid generated image")
}

fn landscape_color(u: f32, v: f32) -> Color {
    // From the front to the back: height of the ridge and its color.
    let ridges = [
        (
            0.86 + 0.05 * (u * 7.0 + 1.0).sin(),
            Color::rgba(22, 45, 78, 255),
        ),
        (
            0.74 + 0.07 * (u * 5.0 + 3.6).sin(),
            Color::rgba(40, 78, 120, 255),
        ),
        (
            0.62 + 0.08 * (u * 4.0 + 0.4).sin(),
            Color::rgba(84, 126, 170, 255),
        ),
    ];
    if let Some((_, color)) = ridges.into_iter().find(|&(ridge, _)| v > ridge) {
        return color;
    }
    let sky = Color::rgba(70, 116, 196, 255).lerp(&Color::rgba(255, 205, 160, 255), v / 0.7);
    let distance = ((u - 0.68) * 1.5).hypot(v - 0.34);
    // A pixel or two of the edge blend into the sky.
    let sun = ((0.092 - distance) * 160.0).clamp(0.0, 1.0);
    sky.lerp(&Color::rgba(255, 244, 214, 255), sun)
}
