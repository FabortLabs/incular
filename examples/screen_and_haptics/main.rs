//! A screen that stays on for as long as you want, and every haptic effect.
use incular::{
    device::DeviceError,
    haptics::{self, Haptic},
    material::{FilledButton, OutlinedButton},
    prelude::*,
    reactive::{Action, ActionError, ActionState},
    screen::{self, KeepOn},
};
use std::sync::Arc;
use ui::Ui;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

const EFFECTS: [(&str, Haptic); 8] = [
    ("Selection", Haptic::SelectionClick),
    ("Light", Haptic::LightImpact),
    ("Medium", Haptic::MediumImpact),
    ("Heavy", Haptic::HeavyImpact),
    ("Success", Haptic::SuccessNotification),
    ("Warning", Haptic::WarningNotification),
    ("Error", Haptic::ErrorNotification),
    ("Vibrate", Haptic::Vibrate),
];

type Play = Action<Haptic, (), DeviceError>;

/// The screen stays on for as long as the action holds the result.
type Hold = Action<bool, Option<Arc<KeepOn>>, DeviceError>;

async fn hold(on: bool) -> Result<Option<Arc<KeepOn>>, DeviceError> {
    if !on {
        return Ok(None);
    }
    let mut screen = screen::keep_on();
    screen.started().await?;
    Ok(Some(Arc::new(screen)))
}

fn main() {
    let screen = Hold::new(hold);
    let play = Play::new(haptics::play);
    let mut options = WindowOptions::new("Screen and haptics");
    options.initial_logical_size = Size::new(720.0, 560.0);
    let app = Application::new_with_options(options, move |cx| {
        let ui = Ui::new(cx);
        ui.page(
            "Screen and haptics",
            "What a phone can do while you look at it or hold it.",
            [screen_section(&ui, &screen), haptic_section(&ui, &play)],
        )
    })
    .expect("valid application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("screen and haptics application");
}

fn screen_section(ui: &Ui, screen: &Hold) -> Widget {
    let state = screen.state();
    let is_on = matches!(state, ActionState::Ready(Some(_)));
    let status = match state {
        ActionState::Error(ActionError::Operation(error)) => error.to_string(),
        _ if is_on => "The screen stays on.".to_owned(),
        _ => "The screen turns off as usual.".to_owned(),
    };
    let set = |on: bool| {
        let screen = screen.clone();
        move || {
            let _ = screen.dispatch(on);
        }
    };
    ui.section(
        "Screen",
        "For a recipe or a map, which you look at without touching it.",
        ui.stack([
            ui.flow([
                FilledButton::new("Keep the screen on")
                    .enabled(!is_on)
                    .on_click(set(true))
                    .into(),
                OutlinedButton::new("Let it turn off")
                    .enabled(is_on)
                    .on_click(set(false))
                    .into(),
            ]),
            ui.muted(status).into(),
        ]),
    )
}

fn haptic_section(ui: &Ui, play: &Play) -> Widget {
    let status = match play.state() {
        ActionState::Error(ActionError::Operation(error)) => error.to_string(),
        _ => "Tap one and feel it.".to_owned(),
    };
    ui.section(
        "Haptics",
        "Short vibrations that go with what happens on the screen.",
        ui.stack([
            ui.flow(EFFECTS.map(|(name, haptic)| {
                let play = play.clone();
                OutlinedButton::new(name)
                    .on_click(move || {
                        let _ = play.dispatch(haptic);
                    })
                    .into()
            })),
            ui.muted(status).into(),
        ]),
    )
}
