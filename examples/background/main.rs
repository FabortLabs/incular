//! A task that runs every 15 minutes, also while the app is closed on phones,
//! and an upload that goes on when the user turns to another app.
use incular::{
    background::{self, Capabilities, Schedule, Work},
    core::time::Duration,
    device::{self, DeviceError},
    material::{FilledButton, OutlinedButton},
    platform::CapabilitySupport,
    prelude::*,
    reactive::{Action, ActionError, ActionState},
};
use std::sync::atomic::{AtomicU32, Ordering};
use ui::Ui;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

/// Runs again and again.
const SYNC: &str = "sync";
/// Runs once, when the user asks for it.
const SYNC_ONCE: &str = "sync-once";

type Run = Action<(), (), DeviceError>;

thread_local! {
    /// They belong to the UI thread.
    static SYNCED: Signal<u32> = Signal::new(0);
    static UPLOADED: Signal<u8> = Signal::new(0);
    static CAPABILITIES: Signal<Capabilities> = Signal::new(Capabilities::default());
}

fn main() {
    // Before `run`: a phone may start the app only for the task.
    background::register(SYNC, |_| sync());
    background::register(SYNC_ONCE, |_| sync());
    drop(background::schedule(
        Schedule::new(SYNC)
            .every(Duration::from_mins(15))
            .needs_network(),
    ));
    // The system tells once the application runs, after its first build.
    drop(device::spawn(async {
        device::post_to_ui_thread(|| {
            CAPABILITIES.with(|can| can.set(background::capabilities()));
        });
        Ok(())
    }));

    let sync_now = Run::new(|()| background::run_now(SYNC));
    let upload = Run::new(|()| background::finish("Uploading photos", upload));
    let mut options = WindowOptions::new("Background");
    options.initial_logical_size = Size::new(720.0, 680.0);
    let app =
        Application::new_with_options(options, move |cx| page(&Ui::new(cx), &sync_now, &upload))
            .expect("valid application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("background application");
}

/// Stands for a request to a server.
async fn sync() -> Result<(), DeviceError> {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    device::sleep(Duration::from_millis(500)).await?;
    let count = COUNT.fetch_add(1, Ordering::Relaxed) + 1;
    println!("Synced: {count}");
    device::post_to_ui_thread(move || {
        SYNCED.with(|synced| synced.set(count));
    });
    Ok(())
}

/// Stands for a long upload.
async fn upload(work: Work) -> Result<(), DeviceError> {
    const PHOTOS: u8 = 20;
    for photo in 1..=PHOTOS {
        device::sleep(Duration::from_millis(500)).await?;
        work.progress(f32::from(photo) / f32::from(PHOTOS));
        work.message(format!("{photo} of {PHOTOS}"));
        let percent = photo * (100 / PHOTOS);
        device::post_to_ui_thread(move || {
            UPLOADED.with(|uploaded| uploaded.set(percent));
        });
    }
    println!("Uploaded.");
    Ok(())
}

fn page(ui: &Ui, sync_now: &Run, upload: &Run) -> Widget {
    let can = CAPABILITIES.with(Signal::get);
    let answer = |support| match support {
        CapabilitySupport::Supported => "Yes",
        CapabilitySupport::Unsupported => "No",
        CapabilitySupport::Unknown => "Unknown",
    };
    let synced = match (sync_now.state(), SYNCED.with(Signal::get)) {
        (ActionState::Error(ActionError::Operation(error)), _) => error.to_string(),
        (_, 0) => "Not synced yet.".to_owned(),
        (_, 1) => "Synced once.".to_owned(),
        (_, count) => format!("Synced {count} times."),
    };
    let uploaded = match upload.state() {
        ActionState::Idle => "Nothing to upload.".to_owned(),
        ActionState::Ready(()) => "Uploaded.".to_owned(),
        ActionState::Error(ActionError::Operation(error)) => error.to_string(),
        _ => format!("Uploading: {}%", UPLOADED.with(Signal::get)),
    };
    let start = |run: &Run| {
        let run = run.clone();
        move || {
            let _ = run.dispatch(());
        }
    };
    ui.page(
        "Background",
        "Work that goes on without you.",
        [
            ui.section(
                "Sync",
                "Every 15 minutes while there is a network, at a moment the system picks.",
                ui.stack([
                    ui.flow([
                        FilledButton::new("Sync now")
                            .on_click(start(sync_now))
                            .into(),
                        OutlinedButton::new("In 10 seconds")
                            .on_click(|| {
                                let soon = Schedule::new(SYNC_ONCE).after(Duration::from_secs(10));
                                drop(background::schedule(soon));
                            })
                            .into(),
                    ]),
                    ui.muted(synced).into(),
                    ui.fact("Also after the app has closed", answer(can.closed)),
                ]),
            ),
            ui.section(
                "Upload",
                "Takes 10 seconds. Turn to another app meanwhile.",
                ui.stack([
                    ui.flow([FilledButton::new("Upload").on_click(start(upload)).into()]),
                    ui.muted(uploaded).into(),
                    ui.fact("Goes on after you leave", answer(can.finish)),
                ]),
            ),
        ],
    )
}
