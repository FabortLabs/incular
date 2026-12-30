//! A login token in the store that the system has for secrets. It is there
//! again when the app starts the next time.

use incular::device::DeviceError;
use incular::material::{FilledButton, OutlinedButton};
use incular::prelude::*;
use incular::reactive::{Action, ActionError, ActionState, Effect};
use incular::secrets::{self, Secrets};
use incular::text::TextEditingController;
use ui::Ui;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

const APP: &str = "dev.incular.examples.secrets";

/// Saves, reads and forgets a value, away from the token.
async fn check() -> Result<(), DeviceError> {
    let secrets = Secrets::open_named(APP, "check");
    let value: Vec<u8> = (0..=255).collect();
    secrets.set("any key: ü/", value.clone()).await?;
    let read = secrets.get_bytes("any key: ü/").await?;
    secrets.clear().await?;
    let gone = secrets.get_bytes("any key: ü/").await?;
    if read == Some(value) && gone.is_none() {
        Ok(())
    } else {
        Err(DeviceError::Platform {
            code: 0,
            message: "a value did not come back as it was saved".into(),
        })
    }
}

fn main() {
    let secrets = Secrets::open(APP);
    let check = Action::new(|()| check());
    // Each step answers with the token there is after it.
    let token = Action::new(move |new: Option<String>| {
        let secrets = secrets.clone();
        async move {
            match new.as_deref() {
                None => {}
                Some("") => secrets.remove("token").await?,
                Some(token) => secrets.set("token", token).await?,
            }
            secrets.get("token").await
        }
    });
    let start = Effect::new({
        let (check, token) = (check.clone(), token.clone());
        move || {
            // Fails only when the window is closing.
            let _ = (check.dispatch(()), token.dispatch(None));
        }
    });
    let text = TextEditingController::with_text("a token from the server");
    let focus = FocusNode::new();

    let mut options = WindowOptions::new("Secrets");
    options.initial_logical_size = Size::new(800.0, 640.0);
    let app = Application::new_with_options(options, move |cx| {
        start.mount();
        let ui = Ui::new(cx);
        let ask = |new: fn(&TextEditingController) -> Option<String>| {
            let (token, text) = (token.clone(), text.clone());
            move || {
                let _ = token.dispatch(new(&text));
            }
        };
        let saved = describe(token.state(), |token| match token {
            Some(token) => token.clone(),
            None => "None yet".to_owned(),
        });
        let login = ui.section(
            "Token",
            "Saved until you forget it, also after the app ends.",
            ui.stack([
                ui.field(&text, &focus).placeholder("Token").into(),
                ui.flow([
                    FilledButton::new("Save")
                        .on_click(ask(|text| Some(text.text())))
                        .into(),
                    OutlinedButton::new("Read").on_click(ask(|_| None)).into(),
                    OutlinedButton::new("Forget")
                        .on_click(ask(|_| Some(String::new())))
                        .into(),
                ]),
                ui.fact("Saved", saved),
            ]),
        );
        let is_protected = secrets::capabilities().system_store.is_supported();
        let system = ui.section(
            "This system",
            "What the app found out when it started.",
            ui.stack([
                ui.fact(
                    "Save, read, forget",
                    describe(check.state(), |()| "Works".into()),
                ),
                ui.fact(
                    "Kept by",
                    if is_protected {
                        "The system"
                    } else {
                        "This page"
                    },
                ),
            ]),
        );
        ui.page(
            "Secrets",
            "Tokens and passwords in the system's own store.",
            [login, system],
        )
    })
    .expect("valid secrets application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native secrets application");
}

fn describe<T>(state: ActionState<T, DeviceError>, ready: impl Fn(&T) -> String) -> String {
    match &state {
        ActionState::Idle | ActionState::Loading => "Asking the system…".to_owned(),
        ActionState::Ready(value) => ready(value),
        ActionState::Error(ActionError::Operation(error)) => {
            eprintln!("{error}");
            match error {
                DeviceError::Unavailable => "The store is locked or missing",
                DeviceError::Unsupported => "Not here",
                _ => "Failed",
            }
            .to_owned()
        }
        ActionState::Error(_) => "The app is closing".to_owned(),
    }
}
