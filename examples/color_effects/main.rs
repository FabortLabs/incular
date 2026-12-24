//! Color-matrix, blend-mode, and ordered effect-chain showcase.
use incular::material::RawMaterialButton;
use incular::prelude::*;
use incular::time::Instant;
use incular::widgets::internal::{Blend, ColorFilterController, Effects};
use std::{cell::Cell, rc::Rc, time::Duration};

fn gradient() -> LinearGradient {
    LinearGradient {
        start: Offset::ZERO,
        end: Offset::new(220., 0.),
        stops: GradientStops::new(vec![
            GradientStop {
                offset: 0.,
                color: Color::rgba(70, 125, 230, 230),
            },
            GradientStop {
                offset: 0.5,
                color: Color::rgba(220, 80, 170, 190),
            },
            GradientStop {
                offset: 1.,
                color: Color::rgba(55, 205, 180, 210),
            },
        ]),
        tile_mode: Default::default(),
    }
}

fn card(label: &str, brush: impl Into<Brush>) -> Widget {
    DecoratedBox::new(Text::new(label).color(Color::WHITE))
        .size(Size::new(170., 62.))
        .background(brush)
        .radius(10.)
        .into()
}

// Local ember palette.
const DEMO_CANVAS: Color = Color::rgba(30, 27, 25, 255);
const DEMO_TEXT: Color = Color::rgba(251, 243, 227, 255);

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;

fn main() {
    let saturation = ColorFilterController::new(ColorFilter::saturate(0.));
    let animate_target = Rc::new(Cell::new(false));
    let image = ImageHandle::from_rgba8(
        2,
        2,
        [
            255, 220, 80, 220, 40, 60, 110, 170, 40, 60, 110, 120, 255, 100, 100, 220,
        ],
    )
    .expect("generated transparent image");

    let app = Application::new(move |_| -> Widget {
        let root: Widget = {
            let content: Widget = {
                let saturation_for_button = saturation.clone();
                let animate_target_for_button = animate_target.clone();
                Widget::from(Column::new(Vec::<Widget>::from([
                    Text::new("Incular Color Effects")
                        .style(TextStyle {
                            inherit: false,
                            size: 28.,
                            color: Color::rgba(255, 230, 165, 255),
                            ..TextStyle::default()
                        })
                        .into(),
                    Text::new("Straight-RGBA color matrices over premultiplied retained textures")
                        .color(DEMO_TEXT)
                        .into(),
                    Wrap::new(Vec::<Widget>::from([
                        card("Original", Color::rgba(70, 125, 230, 255)),
                        ColorFiltered::new(
                            ColorFilter::grayscale(1.),
                            card("Grayscale", Color::rgba(70, 190, 180, 255)),
                        )
                        .into(),
                        ColorFiltered::new(
                            ColorFilter::sepia(1.),
                            card("Sepia", Color::rgba(230, 120, 80, 255)),
                        )
                        .into(),
                    ]))
                    .spacing(8.)
                    .run_spacing(8.)
                    .into(),
                    Wrap::new(Vec::<Widget>::from([
                        ColorFiltered::controlled(
                            saturation.clone(),
                            card("Animated saturation", Color::rgba(220, 90, 170, 255)),
                        )
                        .into(),
                        ColorFiltered::new(
                            ColorFilter::contrast(1.8),
                            card("High contrast", Color::rgba(100, 170, 230, 255)),
                        )
                        .into(),
                    ]))
                    .spacing(8.)
                    .run_spacing(8.)
                    .into(),
                    Text::new("Blend modes: overlapping transparent groups")
                        .color(DEMO_TEXT)
                        .into(),
                    // Each card starts under the end of the one before it.
                    SizedBox::new()
                        .width(326.)
                        .height(62.)
                        .child(Stack::new([
                            Widget::from(
                                Positioned::new(card("Destination", Color::rgba(240, 80, 80, 230)))
                                    .left(0.),
                            ),
                            Positioned::new(Blend::new(
                                BlendMode::Multiply,
                                card("Multiply", Color::rgba(80, 120, 240, 190)),
                            ))
                            .left(78.)
                            .into(),
                            Positioned::new(Blend::new(
                                BlendMode::Screen,
                                card("Screen", Color::rgba(80, 230, 180, 170)),
                            ))
                            .left(156.)
                            .into(),
                        ]))
                        .into(),
                    Wrap::new(Vec::<Widget>::from([
                        Image::new(image.clone())
                            .width(70.)
                            .height(70.)
                            .fit(BoxFit::Fill)
                            .into(),
                        Blend::new(
                            BlendMode::Overlay,
                            card("Overlay", Color::rgba(250, 180, 70, 180)),
                        )
                        .into(),
                        Blend::new(
                            BlendMode::Difference,
                            card("Difference", Color::rgba(90, 220, 240, 180)),
                        )
                        .into(),
                    ]))
                    .spacing(8.)
                    .run_spacing(8.)
                    .into(),
                    Text::new("Effect ordering: blur → grayscale versus grayscale → blur")
                        .color(DEMO_TEXT)
                        .into(),
                    Wrap::new(Vec::<Widget>::from([
                        Effects::new(card("blur then grayscale", gradient()))
                            .blur(5.)
                            .color_filter(ColorFilter::grayscale(1.))
                            .build(),
                        Effects::new(card("grayscale then blur", gradient()))
                            .color_filter(ColorFilter::grayscale(1.))
                            .blur(5.)
                            .build(),
                    ]))
                    .spacing(8.)
                    .run_spacing(8.)
                    .into(),
                    RawMaterialButton::new("Animate saturation")
                        .on_press(move || {
                            let target = if animate_target_for_button.get() {
                                0.
                            } else {
                                1.
                            };
                            animate_target_for_button.set(!animate_target_for_button.get());
                            saturation_for_button.animate_to(
                                ColorFilter::saturate(target),
                                Duration::from_millis(700),
                                Instant::now(),
                            );
                        })
                        .into(),
                ])))
            };
            Container::new()
                .background(DEMO_CANVAS)
                .alignment(Alignment::TOP_LEFT)
                .child(DefaultTextStyle::new(
                    TextStyle::new().color(DEMO_TEXT),
                    SingleChildScrollView::new(content),
                ))
                .into()
        };
        Directionality::new(TextDirection::Ltr, root).into()
    })
    .expect("valid color effects application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native color effects application");
}
