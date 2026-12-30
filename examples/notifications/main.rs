//! A tea timer: a notification when the tea is ready, now or in ten seconds,
//! with a button to let it steep longer, and what the user did with it.
use incular::{
    device::{self, DeviceError},
    material::{FilledButton, OutlinedButton},
    notifications::{self, Notification},
    prelude::*,
    reactive::{Action, ActionError, ActionState},
};
use std::time::Duration;
use ui::Ui;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

const TEA: &str = "tea";
const LONGER: &str = "longer";

type Show = Action<Notification, (), DeviceError>;

thread_local! {
    /// Belongs to the UI thread, where the listener hands it each response.
    static STATUS: Signal<String> = Signal::new("Nothing yet.".to_owned());
}

fn main() {
    let show = Show::new(Notification::show);
    let mut options = WindowOptions::new("Notifications");
    options.initial_logical_size = Size::new(720.0, 480.0);
    let app = Application::new_with_options(options, move |cx| page(&Ui::new(cx), &show))
        .expect("valid application");
    listen(&app);
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("notifications application");
}

fn tea() -> Notification {
    let tea = Notification::new("Tea is ready")
        .id(TEA)
        .body("It has steeped for 4 minutes.");
    // Safari and Firefox show no buttons.
    if notifications::capabilities().actions.is_supported() {
        tea.action(LONGER, "Steep longer")
    } else {
        tea
    }
}

/// Hears of each response, also of the one that started the app.
fn listen(app: &Application) {
    let dispatcher = app.dispatcher();
    // Goes on for as long as the app runs.
    drop(device::spawn(async move {
        let mut responses = notifications::responses();
        while let Some(response) = responses.try_next().await? {
            dispatcher.dispatch(move |_| {
                let status = match response.action.as_deref() {
                    Some(LONGER) => "You let it steep longer.",
                    _ => "You opened the notification.",
                };
                STATUS.with(|text| text.set(status.to_owned()));
            });
        }
        Ok(())
    }));
}

fn page(ui: &Ui, show: &Show) -> Widget {
    let can = notifications::capabilities();
    let button = |delay: Duration| {
        let show = show.clone();
        move || {
            let notification = tea();
            let _ = show.dispatch(if delay.is_zero() {
                notification
            } else {
                notification.after(delay)
            });
        }
    };
    let result = match show.state() {
        ActionState::Error(ActionError::Operation(error)) => error.to_string(),
        _ => STATUS.with(Signal::get),
    };
    ui.page(
        "Notifications",
        "The system asks before the first one.",
        [ui.section(
            "Tea timer",
            "Tap the notification or its button, and this page hears of it.",
            ui.stack([
                ui.flow([
                    FilledButton::new("Show")
                        .on_click(button(Duration::ZERO))
                        .into(),
                    OutlinedButton::new("In 10 seconds")
                        .enabled(can.schedule.is_supported())
                        .on_click(button(Duration::from_secs(10)))
                        .into(),
                    OutlinedButton::new("Cancel")
                        .on_click(|| drop(notifications::cancel(TEA)))
                        .into(),
                ]),
                ui.muted(result).into(),
            ]),
        )],
    )
}
