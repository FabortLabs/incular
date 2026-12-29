//! Section 1: continuously animating widgets, so frames stream constantly.
use super::theme::*;
use super::ui::{BLUE, TEAL, Ui};
use incular::controls_prelude::Progress;
use incular::prelude::*;
use std::time::Duration;

#[derive(Clone)]
pub struct Motion {
    slide: AnimationController,
    spin: AnimationController,
}

impl Motion {
    pub fn new() -> Self {
        Self {
            slide: AnimationController::new(Duration::from_millis(2400)),
            spin: AnimationController::new(Duration::from_millis(1100)),
        }
    }
}

/// How far the card slides, and how wide it is.
const TRACK: f32 = 150.;
const CARD: f32 = 130.;

pub fn view(ui: &Ui, motion: &Motion) -> Widget {
    let spinner = ticking(&motion.spin, false, |value| {
        Transform::rotation(
            value * std::f32::consts::TAU,
            Container::new()
                .width(56.)
                .height(56.)
                .radius(12.)
                .color(BLUE)
                .alignment(Alignment::TOP_CENTER)
                .padding(EdgeInsets::all(8.))
                .child(swatch(12., 12., Color::WHITE)),
        )
        .into()
    });
    let look = ui.clone();
    let spinner_card = ui.section(
        "Spinner",
        "A rotating box and an indeterminate progress bar.",
        ui.stack([
            Container::new()
                .height(88.)
                .padding(EdgeInsets::symmetric(12., 0.))
                .alignment(Alignment::CENTER_LEFT)
                .child(spinner)
                .into(),
            Progress::new().indeterminate(true).into(),
            ticking(&motion.spin, false, move |value| {
                look.fact("Rotation", format!("{value:.2} turns"))
            }),
        ]),
    );

    let fill = ui.canvas;
    let slider = ticking(&motion.slide, true, move |value| {
        let eased = value * value * (3. - 2. * value);
        Container::new()
            .height(88.)
            .padding(EdgeInsets::symmetric(12., 0.))
            .color(fill)
            .radius(8.)
            .alignment(Alignment::CENTER_LEFT)
            .child(Transform::translation(
                Offset::new(eased * TRACK, 0.),
                Container::new()
                    .width(CARD)
                    .height(56.)
                    .radius(8.)
                    .color(TEAL)
                    .alignment(Alignment::CENTER)
                    .child(on_tone("Sliding card")),
            ))
            .into()
    });
    let look = ui.clone();
    let slide = motion.slide.clone();
    let slide_card = ui.section(
        "Sliding card",
        "The DevTools animation speed slows it down or speeds it up.",
        ui.stack([
            slider,
            ticking(&motion.slide, true, move |value| {
                look.stack([
                    look.fact("Controller value", format!("{value:.2}")),
                    look.fact("Status", format!("{:?}", slide.status())),
                ])
            }),
        ]),
    );
    page(
        ui,
        "Live motion",
        "Frames stream without a pause. Start the app with --devtools to watch them.",
        vec![spinner_card, slide_card],
    )
}
