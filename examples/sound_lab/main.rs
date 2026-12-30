//! A voice recorder, and a tone that is made while it plays,
//! so its pitch follows a slider at once.
use incular::{
    audio::{self, AudioSamples, Playback, Recording},
    device::DeviceError,
    material::{FilledButton, OutlinedButton, Slider},
    prelude::*,
    reactive::{Action, ActionError, ActionState},
};
use std::{
    f32::consts::TAU,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicU32, Ordering},
    },
};
use ui::Ui;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

/// In hertz.
const PITCHES: std::ops::RangeInclusive<f32> = 110.0..=880.0;

/// The recording that runs, which an action cannot copy.
type Running = Arc<Mutex<Option<Recording>>>;

fn main() {
    let recorder = Recorder::new();
    let tone = Tone::new();
    let mut options = WindowOptions::new("Sound lab");
    options.initial_logical_size = Size::new(800.0, 640.0);
    let app = Application::new_with_options(options, move |cx| {
        let ui = Ui::new(cx);
        ui.page(
            "Sound lab",
            "Sound sample by sample, in and out.",
            [recorder.section(&ui), tone.section(&ui)],
        )
    })
    .expect("valid application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native sound application");
}

struct Recorder {
    running: Running,
    /// Turns the microphone on or off, and answers whether it is on.
    power: Action<bool, bool, DeviceError>,
    recorded: Signal<Option<AudioSamples>>,
    /// Answers when all was heard.
    replay: Action<AudioSamples, (), DeviceError>,
}

impl Recorder {
    fn new() -> Self {
        let running = Running::default();
        let kept = running.clone();
        Self {
            running,
            power: Action::new(move |on: bool| {
                let kept = kept.clone();
                async move {
                    if on {
                        let recording = audio::microphone().await?.record();
                        *kept.lock().unwrap_or_else(PoisonError::into_inner) = Some(recording);
                    }
                    Ok(on)
                }
            }),
            recorded: Signal::new(None),
            replay: Action::new(|recorded: AudioSamples| async move {
                let playback = audio::play(recorded.source()).await?;
                playback.finished().await
            }),
        }
    }

    fn section(&self, ui: &Ui) -> Widget {
        let state = self.power.state();
        let is_recording = matches!(state, ActionState::Ready(true));
        let mut controls = Vec::new();
        if is_recording {
            let (power, running, recorded) = (
                self.power.clone(),
                self.running.clone(),
                self.recorded.clone(),
            );
            controls.push(
                FilledButton::new("Stop")
                    .on_click(move || {
                        let mut running = running.lock().unwrap_or_else(PoisonError::into_inner);
                        if let Some(recording) = running.take() {
                            recorded.set(Some(recording.finish()));
                        }
                        _ = power.dispatch(false);
                    })
                    .into(),
            );
        } else {
            let power = self.power.clone();
            controls.push(
                FilledButton::new("Record")
                    // Fails only when the window is closing.
                    .on_click(move || _ = power.dispatch(true))
                    .into(),
            );
        }
        let note = match (state, self.recorded.get()) {
            (ActionState::Loading, _) => "Asking for the microphone".into(),
            (ActionState::Error(ActionError::Operation(error)), _) => error.to_string(),
            (ActionState::Error(ActionError::Runtime(_)), _) => {
                "The microphone did not answer".into()
            }
            (ActionState::Ready(true), _) => "Recording".into(),
            (ActionState::Idle | ActionState::Ready(false), Some(recorded)) => {
                let replay = self.replay.clone();
                let samples = recorded.clone();
                controls.push(
                    OutlinedButton::new("Play")
                        .on_click(move || _ = replay.dispatch(samples.clone()))
                        .into(),
                );
                format!(
                    "{:.1} seconds, {:.0}% loud",
                    recorded.duration().as_secs_f32(),
                    recorded.level() * 100.0
                )
            }
            (ActionState::Idle | ActionState::Ready(false), None) => "Nothing yet".into(),
        };
        controls.push(ui.muted(note).into());
        ui.section(
            "Your voice",
            "The recording stays in memory until you make another.",
            ui.flow(controls),
        )
    }
}

struct Tone {
    /// The bits of an `f32`, for the thread that makes the sound.
    pitch: Arc<AtomicU32>,
    shown: Signal<f32>,
    power: Action<bool, Option<Playback>, DeviceError>,
}

impl Tone {
    fn new() -> Self {
        let start = 220.0_f32;
        let pitch = Arc::new(AtomicU32::new(start.to_bits()));
        let shared = pitch.clone();
        Self {
            pitch,
            shown: Signal::new(start),
            power: Action::new(move |on: bool| {
                // Inside the click, as browsers want it.
                let playback = on.then(|| play(shared.clone()));
                async move {
                    match playback {
                        Some(playback) => playback.await.map(Some),
                        None => Ok(None),
                    }
                }
            }),
        }
    }

    fn section(&self, ui: &Ui) -> Widget {
        let state = self.power.state();
        let is_on = matches!(state, ActionState::Ready(Some(_)));
        let power = self.power.clone();
        let (pitch, shown) = (self.pitch.clone(), self.shown.clone());
        let (low, high) = (*PITCHES.start(), *PITCHES.end());
        let hertz = self.shown.get();
        let note = match state {
            ActionState::Error(ActionError::Operation(error)) => error.to_string(),
            _ => format!("{hertz:.0} Hz"),
        };
        ui.section(
            "A tone",
            "Its samples are computed a moment before you hear them.",
            ui.stack([
                Slider::new((hertz - low) / (high - low))
                    .on_changed(move |part| {
                        let hertz = low + part * (high - low);
                        pitch.store(hertz.to_bits(), Ordering::Relaxed);
                        shown.set(hertz);
                    })
                    .into(),
                ui.flow([
                    OutlinedButton::new(if is_on { "Silence" } else { "Play the tone" })
                        .on_click(move || _ = power.dispatch(!is_on))
                        .into(),
                    ui.muted(note).into(),
                ]),
            ]),
        )
    }
}

fn play(pitch: Arc<AtomicU32>) -> incular::device::DeviceFuture<Playback> {
    let mut phase = 0.0;
    let mut hertz = f32::from_bits(pitch.load(Ordering::Relaxed));
    audio::play(move |sound| {
        let wanted = f32::from_bits(pitch.load(Ordering::Relaxed));
        let rate = sound.sample_rate() as f32;
        for frame in sound.frames() {
            // Glides, because a jump clicks.
            hertz += (wanted - hertz) * 0.002;
            phase = (phase + hertz / rate) % 1.0;
            frame.fill((phase * TAU).sin() * 0.2);
        }
    })
}
