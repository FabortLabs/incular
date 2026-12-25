//! Compound controls in the style of Base UI: each control is a set of parts
//! (`checkbox::Root`, `slider::Root`, `field::Root`, ...) whose state the
//! application owns.

use incular::prelude::*;
use incular_controls::Button as ControlButton;
use incular_controls::prelude::*;
use incular_widgets::internal::TextEditingController;
use ui::Ui;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

/// The controlled state. It lives outside the builder, which runs again when a
/// value it read changes.
struct State {
    remember: Signal<bool>,
    pinned: Signal<bool>,
    volume: Signal<f32>,
    tab: Signal<usize>,
    project: TextEditingController,
}

fn main() {
    let state = State {
        remember: Signal::new(true),
        pinned: Signal::new(true),
        volume: Signal::new(0.65),
        tab: Signal::new(0),
        project: TextEditingController::new(),
    };
    let mut options = WindowOptions::new("Incular Controls — compound controls");
    options.initial_logical_size = Size::new(900.0, 740.0);
    let app = Application::new_with_options(options, move |cx| {
        let ui = Ui::new(cx);
        ui.page(
            "Compound controls",
            "Accessible, stateful controls built from parts.",
            [
                ui.pair(buttons(&ui), tabs(&ui, &state)),
                ui.pair(toggles(&ui, &state), slider(&ui, &state)),
                project_field(&ui, &state),
            ],
        )
    })
    .expect("valid Base UI controls application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native Base UI controls application");
}

fn buttons(ui: &Ui) -> Widget {
    ui.section(
        "Button variants",
        "One primary action, the rest stay quiet.",
        ui.flow([
            PrimaryButton::new("Primary")
                .on_click(|| println!("primary"))
                .into(),
            ControlButton::new("Default")
                .on_click(|| println!("default"))
                .into(),
            GhostButton::new("Ghost")
                .on_click(|| println!("ghost"))
                .into(),
        ]),
    )
}

fn tabs(ui: &Ui, state: &State) -> Widget {
    let selected = state.tab.get();
    let tab = |index: usize, label: &str| {
        let variant = if index == selected {
            ButtonVariant::Primary
        } else {
            ButtonVariant::Ghost
        };
        let tab = state.tab.clone();
        ControlButton::new(label)
            .style(ButtonStyle::new().variant(variant))
            .on_click(move || {
                tab.set(index);
            })
            .into()
    };
    let content = [
        "Three people worked on this project this week.",
        "Created in March, last changed today.",
    ][selected];
    ui.section(
        "Tabs",
        "Two buttons and one selected index.",
        ui.stack([
            ui.flow([tab(0, "Overview"), tab(1, "Details")]),
            ui.body(content).into(),
        ]),
    )
}

fn toggles(ui: &Ui, state: &State) -> Widget {
    let (remember, pinned) = (state.remember.get(), state.pinned.get());
    let set_remember = state.remember.clone();
    let checkbox = checkbox::Root::new()
        .checked(remember)
        .label("Remember me")
        .on_checked_change(move |state| {
            set_remember.set(state.is_checked());
        });
    let set_pinned = state.pinned.clone();
    let switch = switch::Root::new()
        .checked(pinned)
        .on_checked_change(move |value| {
            set_pinned.set(value);
        });
    let set_pinned = state.pinned.clone();
    let color = if pinned {
        ui.colors.on_primary
    } else {
        ui.colors.on_surface
    };
    let toggle = toggle::Toggle::new("Pin")
        .child(ui.strong("Pin").color(color))
        .pressed(pinned)
        .on_pressed_change(move |value| {
            set_pinned.set(value);
        });
    let on_off = |value| if value { "On" } else { "Off" };
    ui.section(
        "Selection and toggles",
        "The switch and the toggle show the same value.",
        ui.stack([
            checkbox.into(),
            Wrap::new([switch.into(), Widget::from(toggle)])
                .spacing(20.0)
                .run_spacing(12.0)
                .cross_axis_alignment(WrapCrossAlignment::Center)
                .into(),
            ui.fact("Remember me", on_off(remember)),
            ui.fact("Pin", on_off(pinned)),
        ]),
    )
}

fn slider(ui: &Ui, state: &State) -> Widget {
    let volume = state.volume.get();
    let set_volume = state.volume.clone();
    ui.section(
        "Slider",
        "Moves in steps of 0.05.",
        ui.stack([
            ui.fact("Volume", format!("{volume:.2}")),
            slider::Root::new()
                .value(volume)
                .step(0.05)
                .on_value_change(move |value| {
                    set_volume.set(value);
                })
                .into(),
        ]),
    )
}

fn project_field(ui: &Ui, state: &State) -> Widget {
    ui.section(
        "Field",
        "A label, the input and its description belong together.",
        field::Root::new()
            .label("Project name")
            .description("Used in the title bar")
            .child(Input::new(state.project.clone()).placeholder("Untitled")),
    )
}
