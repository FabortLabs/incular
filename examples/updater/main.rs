//! An app that updates itself: it looks for a new version, shows how far the
//! download is, restarts into it and can go back. A copy that a store, Flatpak
//! or a browser updates says so instead.

use incular::device;
use incular::material::{FilledButton, LinearProgressIndicator, OutlinedButton};
use incular::prelude::*;
use incular::runtime::UiDispatcher;
use incular::updates::{self, Progress, Started, Update, UpdateError, UpdatedBy};
use ui::Ui;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

/// Where the search for a new version is.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Step {
    Idle,
    Checking,
    Newest,
    Found(Update),
    Installing(Progress),
    /// The next start runs another version.
    Ready,
    Failed(UpdateError),
}

thread_local! {
    /// Belongs to the UI thread, where the work reports to it.
    pub(crate) static STEP: Signal<Step> = Signal::new(Step::Idle);
}

fn main() {
    // First, so that it runs even when the rest of the app cannot.
    let started = updates::start();
    let mut options = WindowOptions::new("Updater");
    options.initial_logical_size = Size::new(560.0, 460.0);
    let app = Application::new_with_options(options, move |cx| page(cx, &started))
        .expect("valid updater application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native updater application");
}

pub(crate) fn page(cx: &BuildContext, started: &Started) -> Widget {
    let ui = Ui::new(cx);
    let version = updates::current_version().unwrap_or_else(|| "a build without a package".into());
    let mut about = vec![ui.fact("This is", version)];
    if let Some(news) = news(started) {
        about.push(ui.body(news).into());
    }
    let sections = [
        ui.section("Version", "What is running now.", ui.stack(about)),
        ui.section(
            "Updates",
            "Signed by the app's maker and checked before they are installed.",
            updater(&ui, STEP.with(Signal::get), &cx.dispatcher()),
        ),
    ];
    ui.page("Updater", "An app that brings its own updates.", sections)
}

/// What the last start did, if the user should know.
pub(crate) fn news(started: &Started) -> Option<String> {
    match started {
        Started::Updated { from } => Some(format!("Updated from {from}.")),
        Started::RolledBack { from } => Some(format!(
            "Version {from} was left. This one is back until a later version is out."
        )),
        Started::UpdateFailed { reason } => Some(format!("The update failed: {reason}")),
        _ => None,
    }
}

fn updater(ui: &Ui, step: Step, results: &UiDispatcher) -> Widget {
    let by = updates::updated_by();
    // Only the app itself has something to press.
    if by != UpdatedBy::App && step == Step::Idle {
        return ui
            .body(format!("This copy of the app is updated by {by}."))
            .into();
    }
    let buttons = || {
        let (check_results, back_results) = (results.clone(), results.clone());
        ui.flow([
            FilledButton::new("Check for updates")
                .on_click(move || check(&check_results))
                .into(),
            OutlinedButton::new("Go back a version")
                .on_click(move || go_back(&back_results))
                .into(),
        ])
    };
    match step {
        Step::Idle => buttons(),
        Step::Checking => ui.body("Looking…").into(),
        Step::Newest => ui.stack([ui.body("This is the newest version.").into(), buttons()]),
        Step::Failed(error) => ui.stack([ui.body(error.to_string()).into(), buttons()]),
        Step::Found(update) => {
            let results = results.clone();
            ui.stack([
                ui.strong(format!("Version {} is out", update.version()))
                    .into(),
                ui.body(update.notes()).into(),
                ui.flow([FilledButton::new("Install")
                    .on_click(move || install(&results, update.clone()))
                    .into()]),
            ])
        }
        Step::Installing(progress) => ui.stack([
            ui.body(format!("{:.0} %", progress.fraction() * 100.0))
                .into(),
            LinearProgressIndicator::new()
                .value(progress.fraction())
                .into(),
        ]),
        Step::Ready => ui.stack([
            ui.body("The other version is ready.").into(),
            ui.flow([FilledButton::new("Restart")
                .on_click(updates::restart)
                .into()]),
        ]),
    }
}

fn show(results: &UiDispatcher, step: Step) {
    results.dispatch(move |_| {
        STEP.with(|shown| shown.set(step));
    });
}

/// Does `work` beside the UI and shows where it ended.
fn work(results: &UiDispatcher, work: impl Future<Output = Step> + Send + 'static) {
    let results = results.clone();
    drop(device::spawn(async move {
        show(&results, work.await);
        Ok(())
    }));
}

fn check(results: &UiDispatcher) {
    show(results, Step::Checking);
    work(results, async {
        match updates::check().await {
            Ok(Some(update)) => Step::Found(update),
            Ok(None) => Step::Newest,
            Err(error) => Step::Failed(error),
        }
    });
}

fn install(results: &UiDispatcher, update: Update) {
    let progress = results.clone();
    work(results, async move {
        let mut installation = update.install();
        while let Some(now) = installation.progress().await {
            show(&progress, Step::Installing(now));
        }
        installation
            .await
            .map_or_else(Step::Failed, |()| Step::Ready)
    });
}

fn go_back(results: &UiDispatcher) {
    work(results, async {
        updates::roll_back()
            .await
            .map_or_else(Step::Failed, |()| Step::Ready)
    });
}
