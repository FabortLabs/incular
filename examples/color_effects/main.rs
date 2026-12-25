//! Color filters, blend modes, and why the order of effects matters, all on
//! one generated picture.

use incular::material::FilledButton;
use incular::prelude::*;
use incular::time::Instant;
use incular::widgets::internal::{Blend, ColorFilterController, Effects};
use std::{cell::Cell, rc::Rc, time::Duration};
use ui::Ui;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

const PICTURE: Size = Size {
    width: 142.0,
    height: 96.0,
};

fn main() {
    let picture = sunset();
    let saturation = ColorFilterController::new(ColorFilter::saturate(0.0));
    let colorful = Rc::new(Cell::new(false));

    let mut options = WindowOptions::new("Color effects");
    options.initial_logical_size = Size::new(880.0, 860.0);
    let app = Application::new_with_options(options, move |cx| {
        let ui = Ui::new(cx);
        let photo = || {
            Image::new(picture.clone())
                .width(PICTURE.width)
                .height(PICTURE.height)
                .fit(BoxFit::Fill)
        };
        let filtered = |name: &str, filter| tile(&ui, name, ColorFiltered::new(filter, photo()));
        let blended = |name: &str, mode| {
            let disc = DecoratedBox::new(SizedBox::from_size(Size::new(64.0, 64.0)))
                .background(Color::rgba(64, 132, 255, 230))
                .radius(32.0);
            let picture = Stack::aligned(
                Alignment::CENTER,
                [photo().into(), Widget::from(Blend::new(mode, disc))],
            );
            tile(&ui, name, picture)
        };
        let animate = {
            let (saturation, colorful) = (saturation.clone(), colorful.clone());
            move || {
                colorful.set(!colorful.get());
                saturation.animate_to(
                    ColorFilter::saturate(if colorful.get() { 1.0 } else { 0.0 }),
                    Duration::from_millis(700),
                    Instant::now(),
                );
            }
        };
        ui.page(
            "Color effects",
            "The GPU filters and blends finished layers; the widgets below stay the same.",
            [
                ui.section(
                    "Color filters",
                    "Each filter is a color matrix over everything its child paints.",
                    ui.stack([
                        tiles([
                            tile(&ui, "Original", photo()),
                            filtered("Grayscale", ColorFilter::grayscale(1.0)),
                            filtered("Sepia", ColorFilter::sepia(1.0)),
                            filtered("High contrast", ColorFilter::contrast(1.8)),
                            tile(
                                &ui,
                                "Animated saturation",
                                ColorFiltered::controlled(saturation.clone(), photo()),
                            ),
                        ]),
                        ui.flow([FilledButton::new("Animate saturation")
                            .on_click(animate)
                            .into()]),
                    ]),
                ),
                ui.section(
                    "Blend modes",
                    "The same blue disc, mixed with the picture below it.",
                    tiles([
                        blended("Source over", BlendMode::SrcOver),
                        blended("Multiply", BlendMode::Multiply),
                        blended("Screen", BlendMode::Screen),
                        blended("Overlay", BlendMode::Overlay),
                        blended("Difference", BlendMode::Difference),
                    ]),
                ),
                ui.section(
                    "Order of effects",
                    "Contrast before the blur keeps hard shapes; after it, it sharpens the haze.",
                    tiles([
                        tile(
                            &ui,
                            "Contrast, then blur",
                            Effects::new(photo())
                                .color_filter(ColorFilter::contrast(4.0))
                                .blur(5.0)
                                .build(),
                        ),
                        tile(
                            &ui,
                            "Blur, then contrast",
                            Effects::new(photo())
                                .blur(5.0)
                                .color_filter(ColorFilter::contrast(4.0))
                                .build(),
                        ),
                    ]),
                ),
            ],
        )
    })
    .expect("valid color effects application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native color effects application");
}

fn tiles<const N: usize>(tiles: [Widget; N]) -> Widget {
    Wrap::new(tiles).spacing(16.0).run_spacing(16.0).into()
}

/// A picture with rounded corners and its name below.
fn tile(ui: &Ui, name: &str, picture: impl Into<Widget>) -> Widget {
    SizedBox::new()
        .width(PICTURE.width)
        .child(
            Column::new([
                Widget::from(ClipRRect::new(8.0, picture)),
                ui.label(name).into(),
            ])
            .main_axis_size(MainAxisSize::Min)
            .cross_axis_alignment(CrossAxisAlignment::Start)
            .spacing(6.0),
        )
        .into()
}

/// A sun over three ridges, drawn at three pixels per logical one.
fn sunset() -> ImageHandle {
    let (width, height) = (PICTURE.width as u32 * 3, PICTURE.height as u32 * 3);
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let (u, v) = (x as f32 / width as f32, y as f32 / height as f32);
            let color = sunset_color(u, v);
            pixels.extend_from_slice(&[color.red, color.green, color.blue, 255]);
        }
    }
    ImageHandle::from_rgba8(width, height, pixels).expect("a full pixel buffer")
}

fn sunset_color(u: f32, v: f32) -> Color {
    let ridge = |base: f32, height: f32, waves: f32, start: f32| {
        base - height * ((u * waves + start).sin() * 0.7 + (u * waves * 2.3 + start).sin() * 0.3)
    };
    if v > ridge(0.88, 0.07, 5.0, 2.4) {
        return Color::rgba(38, 32, 66, 255);
    }
    if v > ridge(0.74, 0.08, 6.0, 0.6) {
        return Color::rgba(92, 52, 104, 255);
    }
    if v > ridge(0.6, 0.06, 4.0, 4.0) {
        return Color::rgba(168, 76, 116, 255);
    }
    let distance = ((u - 0.68) * 1.5).hypot(v - 0.36);
    if distance < 0.13 {
        return Color::rgba(255, 238, 190, 255);
    }
    let sky = Color::rgba(64, 86, 168, 255).lerp(&Color::rgba(252, 160, 106, 255), v / 0.62);
    let glow = (1.0 - (distance - 0.13) / 0.4).clamp(0.0, 1.0);
    sky.lerp(&Color::rgba(255, 214, 150, 255), glow * glow * 0.8)
}
