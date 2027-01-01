//! Sends a link, and a drawing that the app makes, through the share sheet.
use incular::{
    device::DeviceError,
    files::FileHandle,
    material::{FilledButton, OutlinedButton},
    prelude::*,
    reactive::{Action, ActionError, ActionState},
    share::{Outcome, Share},
};
use ui::Ui;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

const DRAWING: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
<circle cx="50" cy="50" r="40" fill="#f5b301"/>
</svg>
"##;

type Send = Action<Share, Outcome, DeviceError>;

fn link() -> Share {
    Share::new()
        .title("Incular")
        .text("Apps for every system in Rust")
        .link("https://github.com/FabortLabs/incular")
}

fn drawing() -> Share {
    Share::new()
        .title("A sun")
        .file(FileHandle::from_bytes("sun.svg", DRAWING))
}

fn main() {
    let send = Send::new(Share::send);
    let mut options = WindowOptions::new("Share");
    options.initial_logical_size = Size::new(720.0, 360.0);
    let app = Application::new_with_options(options, move |cx| {
        let ui = Ui::new(cx);
        ui.page(
            "Share",
            "The system asks who gets it.",
            [section(&ui, &send)],
        )
    })
    .expect("valid application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("share application");
}

fn section(ui: &Ui, send: &Send) -> Widget {
    let status = match send.state() {
        ActionState::Ready(Outcome::Shared) => "Shared.".to_owned(),
        ActionState::Ready(Outcome::Cancelled) => "Nothing was shared.".to_owned(),
        ActionState::Error(ActionError::Operation(error)) => error.to_string(),
        _ => "Nothing is sent before you pick who gets it.".to_owned(),
    };
    let share = |what: fn() -> Share| {
        let send = send.clone();
        move || {
            let _ = send.dispatch(what());
        }
    };
    ui.section(
        "Something to share",
        "A link with a few words, and a file that is only in memory.",
        ui.stack([
            ui.flow([
                FilledButton::new("Share the link")
                    .on_click(share(link))
                    .into(),
                OutlinedButton::new("Share the drawing")
                    .on_click(share(drawing))
                    .into(),
            ]),
            ui.muted(status).into(),
        ]),
    )
}
