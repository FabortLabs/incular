//! How the device is connected, and a query that recovers by itself when the
//! network is back.
use incular::{
    device::{self, DeviceError},
    network::{self, Kind, Status},
    prelude::*,
    runtime::UiDispatcher,
    widgets::Builder,
};
use std::{
    sync::atomic::{AtomicU32, Ordering},
    time::Duration,
};
use ui::Ui;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

type Told = Result<Status, DeviceError>;

thread_local! {
    /// What the system said last. It belongs to the UI thread.
    static TOLD: Signal<Option<Told>> = Signal::new(None);
}

fn main() {
    let cache = QueryCache::new();
    let mut options = WindowOptions::new("Network");
    options.initial_logical_size = Size::new(720.0, 560.0);
    let app = Application::new_with_options(options, move |cx| {
        let ui = Ui::new(cx);
        cache.provide(ui.page(
            "Network",
            "Turn the network off and on again to see both change.",
            [status_section(&ui), query_section(&ui)],
        ))
    })
    .expect("valid application");
    drop(device::spawn(follow(app.dispatcher())));
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("network application");
}

/// Hands each status to the UI thread.
async fn follow(dispatcher: UiDispatcher) -> Result<(), DeviceError> {
    let mut changes = network::changes();
    loop {
        let told = changes.try_next().await;
        let Some(told) = told.transpose() else {
            return Ok(());
        };
        dispatcher.dispatch(move |_| {
            TOLD.with(|shown| shown.set(Some(told)));
        });
    }
}

fn status_section(ui: &Ui) -> Widget {
    let facts = match TOLD.with(Signal::get) {
        None => vec![ui.muted("Asking the system…").into()],
        Some(Err(error)) => vec![ui.muted(error.to_string()).into()],
        Some(Ok(status)) if !status.online => vec![ui.strong("Offline").into()],
        Some(Ok(status)) => vec![
            ui.strong("Connected").into(),
            ui.fact(
                "Through",
                match status.kind {
                    Some(Kind::Wifi) => "Wi-Fi",
                    Some(Kind::Mobile) => "the mobile network",
                    Some(Kind::Wired) => "a cable",
                    _ => "something the system does not tell",
                },
            ),
            ui.fact(
                "Paid by the amount",
                match status.metered {
                    Some(true) => "maybe",
                    Some(false) => "no",
                    None => "the system does not tell",
                },
            ),
        ],
    };
    ui.section(
        "Connection",
        "Connected does not mean that the internet works.",
        ui.stack(facts),
    )
}

/// Stands in for a server that only answers while there is a network, and counts
/// its answers.
async fn fetch_news() -> Result<String, String> {
    static ANSWERS: AtomicU32 = AtomicU32::new(0);

    match network::status().await {
        Ok(status) if !status.online => Err("no network".to_owned()),
        _ => {
            let count = ANSWERS.fetch_add(1, Ordering::Relaxed) + 1;
            Ok(format!("Answer {count} of the server."))
        }
    }
}

fn query_section(ui: &Ui) -> Widget {
    let muted = ui.clone();
    let news = Builder::new(move |context| {
        let news = Query::new("news", fetch_news)
            .stale_after(Duration::ZERO)
            .watch(context);
        let text = match (news.data(), news.error()) {
            (_, Some(error)) => {
                format!("Could not load it: {error}. It loads once you are online.")
            }
            (Some(news), None) => news.as_str().to_owned(),
            (None, None) => "Loading…".to_owned(),
        };
        muted.muted(text).into()
    });
    ui.section(
        "News",
        "A query that loads again by itself when the network is back.",
        news,
    )
}
