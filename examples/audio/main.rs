//! A tune and three sound effects, played by the system's own player.
//!
//! The sounds are made here, as WAV files in memory. `AudioPlayer::network_url`
//! and `AudioPlayer::file` play what is elsewhere, with the same methods.
use std::{f32::consts::TAU, time::Duration};

use incular::{
    material::{FilledButton, OutlinedButton, Slider},
    prelude::*,
};
use ui::Ui;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

const RATE: u32 = 22_050;
/// Notes of the tune, in semitones above A3, a quarter of a second each.
const TUNE: [i32; 32] = [
    3, 7, 10, 15, 10, 7, 3, 7, 0, 3, 7, 12, 7, 3, 0, 3, //
    -4, 0, 3, 8, 3, 0, -4, 0, -2, 2, 5, 10, 5, 2, -2, 2,
];

fn main() {
    let music = AudioPlayer::bytes(wav(&tune()));
    // Loads it, so that the page knows how long it is.
    music.initialize();
    let effects = [("Low", -9), ("Middle", 3), ("High", 15)].map(|(name, semitones)| {
        let effect = AudioPlayer::bytes(wav(&note(semitones, 0.6)));
        effect.initialize();
        (name, effect)
    });

    let mut options = WindowOptions::new("Audio");
    options.initial_logical_size = Size::new(800.0, 640.0);
    let app =
        Application::new_with_options(options, move |cx| page(&Ui::new(cx), &music, &effects))
            .expect("valid application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native audio application");
}

fn page(ui: &Ui, music: &AudioPlayer, effects: &[(&'static str, AudioPlayer); 3]) -> Widget {
    ui.page(
        "Audio",
        "The system's own player, for music and effects.",
        [
            ui.section(
                "A tune",
                "It goes on where it was paused, and starts over at the end.",
                transport(ui, music),
            ),
            ui.section(
                "Effects",
                "Each has a player of its own, so they sound together and over the tune.",
                ui.flow(effects.iter().map(|(name, effect)| {
                    let effect = effect.clone();
                    OutlinedButton::new(*name)
                        .on_click(move || effect.restart())
                        .into()
                })),
            ),
        ],
    )
}

fn transport(ui: &Ui, music: &AudioPlayer) -> Widget {
    let (ui, music) = (ui.clone(), music.clone());
    Builder::new(move |_| {
        let value = music.value();
        let state = match &value.error {
            Some(error) => ui.tag(error.to_string(), ui::ROSE),
            None if !value.is_initialized => ui.tag("Loading", ui::AMBER),
            None => ui
                .muted(format!(
                    "{} / {}",
                    clock(value.position),
                    clock(value.duration)
                ))
                .into(),
        };
        let playing = value.is_playing;
        let (toggle, stop, seek, volume) =
            (music.clone(), music.clone(), music.clone(), music.clone());
        let length = value.duration;
        let part = if length.is_zero() {
            0.
        } else {
            value.position.div_duration_f32(length).min(1.)
        };
        ui.stack([
            Slider::new(part)
                .on_changed(move |part| seek.seek_to(length.mul_f32(part)))
                .into(),
            ui.flow([
                FilledButton::new(if playing { "Pause" } else { "Play" })
                    .on_click(move || {
                        if playing {
                            toggle.pause()
                        } else {
                            toggle.play()
                        }
                    })
                    .into(),
                OutlinedButton::new("Stop")
                    .on_click(move || stop.stop())
                    .into(),
                state,
            ]),
            ui.strong("Volume").into(),
            Slider::new(value.volume)
                .on_changed(move |value| volume.set_volume(value))
                .into(),
        ])
    })
    .into()
}

fn clock(time: Duration) -> String {
    let seconds = time.as_secs();
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

fn tune() -> Vec<f32> {
    let step = RATE as usize / 4;
    // A note rings into the next ones.
    let mut samples = vec![0.; step * TUNE.len() + RATE as usize];
    for (index, semitones) in TUNE.into_iter().enumerate() {
        for (sample, sound) in samples[index * step..].iter_mut().zip(note(semitones, 1.)) {
            *sample += sound * 0.5;
        }
    }
    samples
}

/// A plucked string, `seconds` long.
fn note(semitones: i32, seconds: f32) -> Vec<f32> {
    let pitch = 220. * 2_f32.powf(semitones as f32 / 12.);
    let count = (seconds * RATE as f32) as usize;
    (0..count)
        .map(|index| {
            let time = index as f32 / RATE as f32;
            let wave = |multiple: f32| (time * pitch * multiple * TAU).sin();
            let fade = (1. - time / seconds) * (time * 400.).min(1.) * (-3. * time).exp();
            (wave(1.) + 0.4 * wave(2.) + 0.15 * wave(3.)) * fade * 0.5
        })
        .collect()
}

/// The samples as a WAV file of 16 bits and one channel.
fn wav(samples: &[f32]) -> Vec<u8> {
    let size = samples.len() as u32 * 2;
    let mut file = Vec::with_capacity(44 + samples.len() * 2);
    file.extend_from_slice(b"RIFF");
    file.extend_from_slice(&(36 + size).to_le_bytes());
    file.extend_from_slice(b"WAVEfmt ");
    file.extend_from_slice(&16_u32.to_le_bytes());
    for half in [1_u16, 1] {
        file.extend_from_slice(&half.to_le_bytes());
    }
    file.extend_from_slice(&RATE.to_le_bytes());
    file.extend_from_slice(&(RATE * 2).to_le_bytes());
    for half in [2_u16, 16] {
        file.extend_from_slice(&half.to_le_bytes());
    }
    file.extend_from_slice(b"data");
    file.extend_from_slice(&size.to_le_bytes());
    for sample in samples {
        let sample = (sample.clamp(-1., 1.) * f32::from(i16::MAX)) as i16;
        file.extend_from_slice(&sample.to_le_bytes());
    }
    file
}
