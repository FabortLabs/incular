//! Section 7: labelled, accessible controls for the semantics tree.
use super::theme::*;
use super::ui::Ui;
use incular::controls_prelude::{Button, Checkbox, GhostButton, PrimaryButton, Switch, slider};
use incular::prelude::*;
use incular::text::TextEditingController;

#[derive(Clone)]
pub struct SemanticsLab {
    pub checked: Signal<bool>,
    pub switched: Signal<bool>,
    pub level: Signal<f32>,
    pub presses: Signal<u32>,
    pub name: TextEditingController,
    name_focus: FocusNode,
}

impl SemanticsLab {
    pub fn new() -> Self {
        Self {
            checked: Signal::new(true),
            switched: Signal::new(false),
            level: Signal::new(0.35),
            presses: Signal::new(0),
            name: TextEditingController::with_text("Ada"),
            name_focus: FocusNode::new(),
        }
    }
}

pub fn view(ui: &Ui, lab: &SemanticsLab) -> Widget {
    let press = || {
        let presses = lab.presses.clone();
        move || presses.update(|count| *count += 1)
    };
    let buttons = ui.section(
        "Buttons",
        "Three buttons with visible labels.",
        ui.stack([
            ui.flow([
                PrimaryButton::new("Save changes").on_click(press()).into(),
                Button::new("Cancel").on_click(press()).into(),
                GhostButton::new("Help").into(),
            ]),
            ui.fact("Presses", lab.presses.get().to_string()),
        ]),
    );

    let checked = lab.checked.clone();
    let switched = lab.switched.clone();
    let toggles = ui.section(
        "Checkbox and switch",
        "Their state is exposed as checked and toggled.",
        ui.stack([
            Checkbox::new(checked.get())
                .label("Send me product updates")
                .on_changed(move |on| {
                    checked.set(on);
                })
                .into(),
            Row::new([
                Widget::from(Switch::new(switched.get()).on_changed(move |on| {
                    switched.set(on);
                }))
                .accessibility_label("Dark mode"),
                ui.body("Dark mode").into(),
            ])
            .spacing(12.)
            .into(),
        ]),
    );

    let level = lab.level.clone();
    let slider_card = ui.section(
        "Slider",
        "Exposes its value and both ends of its range.",
        ui.stack([
            ui.fact("Volume", format!("{:.0}%", level.get() * 100.)),
            Widget::from(
                slider::Root::new()
                    .value(level.get())
                    .step(0.05)
                    .on_value_change(move |value| {
                        level.set(value);
                    }),
            )
            .accessibility_label("Volume"),
        ]),
    );

    let field = ui.section(
        "Text field",
        "Exposes its label, its value and the selection.",
        Widget::from(
            ui.field(&lab.name, &lab.name_focus)
                .placeholder("Your name"),
        )
        .accessibility_label("Your name"),
    );

    page(
        ui,
        "Semantics",
        "Inspect the roles, labels, state and actions of these controls in the Semantics tab.",
        vec![buttons, toggles, slider_card, field],
    )
}
