//! Where the device is, how exact that is, and how far it went on a walk.
use incular::{
    device::DeviceError,
    location::{self, LocationOptions, Position},
    material::{FilledButton, OutlinedButton},
    prelude::*,
    reactive::{Action, ActionError, ActionState},
    runtime::UiDispatcher,
};
use std::cell::OnceCell;
use ui::Ui;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

type Find = Action<(), Position, DeviceError>;
type Walk = Action<(), (), DeviceError>;

thread_local! {
    /// The meters walked. It belongs to the UI thread, where the walk adds to it.
    static WALKED: Signal<f64> = Signal::new(0.0);
    static DISPATCHER: OnceCell<UiDispatcher> = const { OnceCell::new() };
}

fn main() {
    let find = Find::new(|()| location::current());
    // Cancelling it drops the positions, which stops the device.
    let walk = Walk::new(|()| follow(dispatcher()));
    let mut options = WindowOptions::new("Location");
    options.initial_logical_size = Size::new(720.0, 600.0);
    let app = Application::new_with_options(options, move |cx| {
        let ui = Ui::new(cx);
        ui.page(
            "Location",
            "The system asks before the first time.",
            [find_section(&ui, &find), walk_section(&ui, &walk)],
        )
    })
    .expect("valid application");
    DISPATCHER.with(|dispatcher| drop(dispatcher.set(app.dispatcher())));
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("location application");
}

fn dispatcher() -> UiDispatcher {
    DISPATCHER.with(|dispatcher| dispatcher.get().expect("set before the run").clone())
}

/// Adds up the way until it is cancelled.
async fn follow(dispatcher: UiDispatcher) -> Result<(), DeviceError> {
    let mut positions = location::positions_with(LocationOptions::new().every_meters(10.0));
    let mut last: Option<Position> = None;
    while let Some(position) = positions.try_next().await? {
        // A part of town is no place to measure from.
        if position.is_approximate {
            continue;
        }
        let meters = last.map_or(0.0, |last| last.distance_to(&position));
        last = Some(position);
        dispatcher.dispatch(move |_| {
            WALKED.with(|walked| walked.update(|walked| *walked += meters));
        });
    }
    Ok(())
}

fn find_section(ui: &Ui, find: &Find) -> Widget {
    let state = find.state();
    let start = find.clone();
    let button = FilledButton::new("Where am I?")
        .enabled(!state.is_loading())
        .on_click(move || {
            let _ = start.dispatch(());
        });
    let mut rows = vec![ui.flow([button.into()])];
    match state {
        ActionState::Idle => {}
        ActionState::Loading => rows.push(ui.muted("Looking for you…").into()),
        ActionState::Ready(position) => rows.extend(facts(ui, &position)),
        ActionState::Error(error) => rows.push(ui.muted(explain(&error)).into()),
    }
    ui.section(
        "Now",
        "One position, as exact as you allow.",
        ui.stack(rows),
    )
}

fn facts(ui: &Ui, position: &Position) -> Vec<Widget> {
    let mut facts = vec![
        ui.fact(
            "Position",
            format!("{:.5}, {:.5}", position.latitude, position.longitude),
        ),
        ui.fact("Within", format!("{:.0} m", position.accuracy)),
    ];
    if let Some(altitude) = position.altitude {
        facts.push(ui.fact("Altitude", format!("{altitude:.0} m")));
    }
    if position.is_approximate {
        facts.push(
            ui.muted(
                "Only the part of town is known: you allowed no more, or this device cannot tell.",
            )
            .into(),
        );
    }
    facts
}

fn walk_section(ui: &Ui, walk: &Walk) -> Widget {
    let state = walk.state();
    let walks = state.is_loading();
    let status = match &state {
        ActionState::Error(ActionError::Operation(error)) => error.to_string(),
        _ => format!("{:.0} m", WALKED.with(Signal::get)),
    };
    let (start, stop) = (walk.clone(), walk.clone());
    ui.section(
        "Walk",
        "Measures the way until you stop, one position every 10 meters.",
        ui.stack([
            ui.flow([
                FilledButton::new("Start")
                    .enabled(!walks)
                    .on_click(move || {
                        WALKED.with(|walked| walked.set(0.0));
                        let _ = start.dispatch(());
                    })
                    .into(),
                OutlinedButton::new("Stop")
                    .enabled(walks)
                    .on_click(move || stop.cancel())
                    .into(),
            ]),
            ui.strong(status).into(),
        ]),
    )
}

fn explain(error: &ActionError<DeviceError>) -> String {
    match error {
        ActionError::Operation(DeviceError::Unavailable) => {
            "The location is turned off, or nothing can tell it.".to_owned()
        }
        ActionError::Operation(error) => error.to_string(),
        ActionError::Runtime(_) => "The search stopped.".to_owned(),
    }
}
