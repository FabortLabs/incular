//! Captures the screen: a live view that stays on the GPU, and screenshots,
//! with the same code on phones, computers and the web.
use incular::{
    device::DeviceError,
    material::{FilledButton, OutlinedButton},
    prelude::*,
    reactive::{Action, ActionError, ActionState, Effect},
    screen_capture::{self, CaptureOptions, DisplayInfo, ScreenCapture, Screenshot},
};
use ui::Ui;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

/// Captures as it is told, or with `None` only lets go of the last capture.
type Capture = Action<Option<CaptureOptions>, Option<ScreenCapture>, DeviceError>;
/// Is `Loading` until the capture ends.
type Watch = Action<ScreenCapture, (), DeviceError>;
type Shutter = Action<(), Option<Screenshot>, DeviceError>;
type Displays = Action<(), Vec<DisplayInfo>, DeviceError>;

fn main() {
    let capture = Capture::new(|options: Option<CaptureOptions>| {
        // Not inside the future: browsers open their dialog only during a tap.
        let started = options.map(screen_capture::start_with);
        async move {
            match started {
                Some(started) => started.await,
                None => Ok(None),
            }
        }
    });
    let watch = Watch::new(|capture: ScreenCapture| capture.stopped());
    let shutter = Shutter::new(|()| screen_capture::screenshot());
    let displays = Displays::new(|()| screen_capture::displays());
    // The user may also stop it outside of the app, in the system's controls.
    let watcher = Effect::new({
        let (capture, watch) = (capture.clone(), watch.clone());
        move || {
            if let ActionState::Ready(Some(running)) = capture.state() {
                // Fails only when the window is closing.
                _ = watch.dispatch(running);
            }
        }
    });

    let mut options = WindowOptions::new("Screen capture");
    options.initial_logical_size = Size::new(800.0, 740.0);
    let app = Application::new_with_options(options, move |cx| {
        watch.mount();
        watcher.mount();
        let ui = Ui::new(cx);
        ui.page(
            "Screen capture",
            "What is on the screen, live or as a picture.",
            [
                live(&ui, &capture, &watch, &displays),
                screenshot(&ui, &shutter),
            ],
        )
    })
    .expect("valid application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native screen capture application");
}

fn live(ui: &Ui, capture: &Capture, watch: &Watch, displays: &Displays) -> Widget {
    let end = watch.state();
    let has_ended = end.is_ready() || end.is_error();
    let (picture, controls): (Widget, Vec<Widget>) = match capture.state() {
        ActionState::Ready(Some(running)) if !has_ended => {
            (running.view().into(), vec![button("Stop", capture, None)])
        }
        state => {
            let note = match (&state, &end) {
                (ActionState::Loading, _) => "Choose what to capture".into(),
                (ActionState::Error(error), _)
                | (ActionState::Ready(Some(_)), ActionState::Error(error)) => explain(error),
                (ActionState::Idle | ActionState::Ready(_), _) => "Nothing is captured".into(),
            };
            let start = button("Capture", capture, Some(CaptureOptions::new()));
            let mut controls = vec![start];
            controls.extend(display_buttons(capture, displays));
            (Center::new(ui.muted(note)).into(), controls)
        }
    };
    ui.section(
        "Live",
        "Frames go from the system to the screen without rebuilding a widget.",
        ui.stack([
            ClipRRect::new(8.0, AspectRatio::new(16.0 / 9.0, ui.well(picture))).into(),
            ui.flow(controls),
        ]),
    )
}

/// A button for each display, where the app may choose one without a dialog.
fn display_buttons(capture: &Capture, displays: &Displays) -> Vec<Widget> {
    if !screen_capture::capabilities().choose_display.is_supported() {
        return Vec::new();
    }
    match displays.state() {
        ActionState::Ready(displays) => displays
            .iter()
            .map(|display| {
                let options = CaptureOptions::new().display(display.id());
                button(display.name(), capture, Some(options))
            })
            .collect(),
        _ => {
            let displays = displays.clone();
            let list = move || _ = displays.dispatch(());
            vec![OutlinedButton::new("List displays").on_click(list).into()]
        }
    }
}

fn button(label: &str, capture: &Capture, options: Option<CaptureOptions>) -> Widget {
    let capture = capture.clone();
    OutlinedButton::new(label)
        .on_click(move || _ = capture.dispatch(options.clone()))
        .into()
}

fn screenshot(ui: &Ui, shutter: &Shutter) -> Widget {
    let picture: Widget = match shutter.state() {
        ActionState::Idle => ui.muted("None yet").into(),
        ActionState::Loading => ui.muted("Choose what to capture").into(),
        ActionState::Ready(None) => ui.muted("You chose nothing").into(),
        ActionState::Ready(Some(screenshot)) => {
            let size = screenshot.size();
            ui.stack([
                SizedBox::new()
                    .height(220.0)
                    .child(Image::new(screenshot.image().clone()).fit(BoxFit::Contain))
                    .into(),
                ui.muted(format!("{} by {} pixels", size.width, size.height))
                    .into(),
            ])
        }
        ActionState::Error(error) => ui.muted(explain(&error)).into(),
    };
    let take = shutter.clone();
    let take = FilledButton::new("Take a screenshot").on_click(move || _ = take.dispatch(()));
    ui.section(
        "Screenshot",
        "One picture, ready to show or to save as PNG.",
        ui.stack([ui.flow([take.into()]), picture]),
    )
}

fn explain(error: &ActionError<DeviceError>) -> String {
    match error {
        ActionError::Operation(error) => error.to_string(),
        ActionError::Runtime(_) => "The system did not answer".into(),
    }
}
