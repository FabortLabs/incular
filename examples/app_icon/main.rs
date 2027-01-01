//! What an app can do with its icon: show a number, and offer shortcuts that open
//! its links. And how it asks for a review in the store.
use incular::{
    badge,
    device::{self, DeviceError},
    icon_shortcuts::{self, Shortcut},
    links,
    material::{FilledButton, OutlinedButton},
    permissions::{self, Permission},
    prelude::*,
    reactive::{Action, ActionError, ActionState},
    runtime::UiDispatcher,
    store_review,
};
use ui::Ui;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

thread_local! {
    /// The link that came last. It belongs to the UI thread.
    static OPENED: Signal<Option<String>> = Signal::new(None);
}

#[derive(Clone)]
struct Icon {
    unread: Signal<u32>,
    badge: Action<u32, (), DeviceError>,
    shortcut: Action<(), (), DeviceError>,
    review: Action<(), (), DeviceError>,
}

fn main() {
    let icon = Icon {
        unread: Signal::new(0),
        badge: Action::new(show_number),
        shortcut: Action::new(|()| {
            icon_shortcuts::set([Shortcut::new("Groceries", "incular-icon://open/groceries")])
        }),
        review: Action::new(|()| store_review::request()),
    };
    let mut options = WindowOptions::new("App icon");
    options.initial_logical_size = Size::new(720.0, 640.0);
    let app = Application::new_with_options(options, move |cx| {
        let ui = Ui::new(cx);
        ui.page(
            "App icon",
            "Look at the icon in the taskbar, the Dock or the home screen.",
            [
                number_section(&ui, &icon),
                shortcut_section(&ui, &icon),
                review_section(&ui, &icon),
            ],
        )
    })
    .expect("valid application");
    drop(device::spawn(follow(app.dispatcher())));
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("app icon application");
}

/// iOS shows no number before the user allows notifications.
async fn show_number(number: u32) -> Result<(), DeviceError> {
    let notifications = Permission::Notifications;
    permissions::request(notifications)
        .await?
        .require(notifications)?;
    badge::set(number).await
}

/// Hands each link to the UI thread.
async fn follow(dispatcher: UiDispatcher) -> Result<(), DeviceError> {
    let mut links = links::incoming();
    while let Some(link) = links.try_next().await? {
        dispatcher.dispatch(move |_| {
            OPENED.with(|opened| opened.set(Some(link.into())));
        });
    }
    Ok(())
}

fn outcome(state: &ActionState<(), DeviceError>, done: &str) -> String {
    match state {
        ActionState::Ready(()) => done.to_owned(),
        ActionState::Error(ActionError::Operation(error)) => error.to_string(),
        _ => String::new(),
    }
}

fn number_section(ui: &Ui, icon: &Icon) -> Widget {
    let change = |to: fn(u32) -> u32| {
        let icon = icon.clone();
        move || {
            let unread = to(icon.unread.get_untracked());
            icon.unread.set(unread);
            let _ = icon.badge.dispatch(unread);
        }
    };
    ui.section(
        "A number",
        format!("{} unread", icon.unread.get()),
        ui.stack([
            ui.flow([
                FilledButton::new("One more")
                    .on_click(change(|unread| unread + 1))
                    .into(),
                OutlinedButton::new("All read")
                    .on_click(change(|_| 0))
                    .into(),
            ]),
            ui.muted(outcome(&icon.badge.state(), "The system has the number."))
                .into(),
        ]),
    )
}

fn shortcut_section(ui: &Ui, icon: &Icon) -> Widget {
    let opened = OPENED.with(Signal::get);
    let shortcut = icon.shortcut.clone();
    ui.section(
        "Shortcuts",
        "Two are declared in Incular.toml. This adds a third.",
        ui.stack([
            ui.flow([OutlinedButton::new("Add a shortcut")
                .on_click(move || {
                    let _ = shortcut.dispatch(());
                })
                .into()]),
            ui.muted(outcome(&icon.shortcut.state(), "It is there."))
                .into(),
            ui.fact("Opened", opened.as_deref().unwrap_or("nothing yet")),
        ]),
    )
}

fn review_section(ui: &Ui, icon: &Icon) -> Widget {
    let review = icon.review.clone();
    ui.section(
        "A review",
        "A real app asks when the user has finished something, not with a button.",
        ui.stack([
            ui.flow([OutlinedButton::new("Ask for a review")
                .on_click(move || {
                    let _ = review.dispatch(());
                })
                .into()]),
            ui.muted(outcome(
                &icon.review.state(),
                "The store was asked. It does not say whether it showed anything.",
            ))
            .into(),
        ]),
    )
}
