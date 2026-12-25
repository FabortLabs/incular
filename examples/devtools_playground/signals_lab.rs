//! Section 4: DevTools-visible, editable signals.
use super::theme::*;
use super::ui::{BLUE, SLATE, Ui};
use incular::controls_prelude::{Button, PrimaryButton, Switch};
use incular::prelude::*;
use std::fmt::Debug;

/// Registers `signal` with the DevTools Signals tab when the `devtools`
/// feature is enabled; otherwise returns it unchanged.
pub fn named<T: Debug + PartialEq + 'static>(signal: Signal<T>, name: &str) -> Signal<T> {
    #[cfg(feature = "devtools")]
    {
        signal.devtools(name).devtools_editable()
    }
    #[cfg(not(feature = "devtools"))]
    {
        let _ = name;
        signal
    }
}

#[derive(Clone)]
pub struct Signals {
    pub counter: Signal<i64>,
    pub label: Signal<String>,
    pub enabled: Signal<bool>,
    pub ratio: Signal<f64>,
}

impl Signals {
    pub fn new() -> Self {
        Self {
            counter: named(Signal::new(0_i64), "playground.counter"),
            label: named(Signal::new("hello".to_owned()), "playground.label"),
            enabled: named(Signal::new(true), "playground.enabled"),
            ratio: named(Signal::new(0.5_f64), "playground.ratio"),
        }
    }
}

pub fn view(ui: &Ui, signals: &Signals) -> Widget {
    let change = |change: fn(&mut i64)| {
        let counter = signals.counter.clone();
        move || counter.update(change)
    };
    let counter_card = ui.section(
        "Counter signal",
        "playground.counter, an i64 that DevTools can edit",
        ui.stack([
            ui.heading(signals.counter.get().to_string()).into(),
            ui.flow([
                PrimaryButton::new("Increment")
                    .on_click(change(|value| *value += 1))
                    .into(),
                Button::new("Decrement")
                    .on_click(change(|value| *value -= 1))
                    .into(),
                Button::new("Reset")
                    .on_click(change(|value| *value = 0))
                    .into(),
            ]),
        ]),
    );

    let label = signals.label.clone();
    let text_card = ui.section(
        "Text signal",
        "playground.label, a String",
        ui.stack([
            ui.heading(label.get()).into(),
            ui.flow([Button::new("Append \"!\"")
                .on_click(move || label.update(|value| value.push('!')))
                .into()]),
        ]),
    );

    let enabled = signals.enabled.clone();
    let ratio = signals.ratio.clone();
    let (on, share) = (enabled.get(), ratio.get().clamp(0., 1.));
    let bar = Container::new()
        .height(8.)
        .radius(4.)
        .color(ui.colors.outline_variant)
        .alignment(Alignment::CENTER_LEFT)
        .child(
            FractionallySizedBox::new(Container::new().height(8.).radius(4.).color(if on {
                BLUE
            } else {
                SLATE
            }))
            .width_factor(share as f32),
        );
    let flag_card = ui.section(
        "Bool and float signals",
        "playground.enabled and playground.ratio",
        ui.stack([
            Row::new([
                Widget::from(Switch::new(on).on_changed(move |on| {
                    enabled.set(on);
                }))
                .accessibility_label("Enabled signal"),
                ui.body(if on { "Enabled" } else { "Disabled" }).into(),
            ])
            .spacing(12.)
            .into(),
            ui.fact("Ratio", format!("{share:.2}")),
            bar.into(),
            ui.flow([Button::new("Ratio +0.1")
                .on_click(move || ratio.update(|value| *value = (*value + 0.1).min(1.)))
                .into()]),
        ]),
    );

    page(
        ui,
        "Signals",
        "Named signals appear in the Signals tab with their subscribers, ready to edit.",
        vec![counter_card, text_card, flag_card],
    )
}
