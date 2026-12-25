//! Real playback with the system's GStreamer. Without one the tests pass
//! unless `INCULAR_REQUIRE_GSTREAMER` is set.
#![cfg(target_os = "linux")]

use std::time::{Duration, Instant};

use incular_runtime::Application;
use incular_widgets::{AudioPlayer, MediaPlayerValue, SizedBox};

/// `milliseconds` of a tone, as a WAV file of 16 bits and one channel.
fn tone(milliseconds: u32) -> Vec<u8> {
    const RATE: u32 = 8000;
    let samples = RATE * milliseconds / 1000;
    let mut file = b"RIFF".to_vec();
    file.extend((36 + samples * 2).to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend(16_u32.to_le_bytes());
    file.extend([1, 0, 1, 0]);
    file.extend(RATE.to_le_bytes());
    file.extend((RATE * 2).to_le_bytes());
    file.extend([2, 0, 16, 0]);
    file.extend(b"data");
    file.extend((samples * 2).to_le_bytes());
    for sample in 0..samples {
        let loud: i16 = if sample % 20 < 10 { 3000 } else { -3000 };
        file.extend(loud.to_le_bytes());
    }
    file
}

struct App(Application);

impl App {
    fn new() -> Self {
        let application = Application::new(|_| SizedBox::expand().into()).unwrap();
        incular_linux::install_media_player(application.dispatcher());
        Self(application)
    }

    /// Runs the application until `player` is as asked. `None` without
    /// GStreamer.
    fn run_until(
        &mut self,
        player: &AudioPlayer,
        done: impl Fn(&MediaPlayerValue) -> bool,
    ) -> Option<MediaPlayerValue> {
        let start = Instant::now();
        loop {
            self.0.process_runtime_work();
            let value = player.value();
            if done(&value) {
                return Some(value);
            }
            if let Some(error) = &value.error {
                let error = error.to_string();
                let missing = error.contains("GStreamer") || error.contains("plug-in");
                assert!(missing, "{error}");
                assert!(
                    std::env::var_os("INCULAR_REQUIRE_GSTREAMER").is_none(),
                    "{error}"
                );
                eprintln!("no GStreamer to test with: {error}");
                return None;
            }
            assert!(start.elapsed() < Duration::from_secs(30), "{value:?}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

#[test]
fn a_sound_in_memory_plays_to_its_end_and_again() {
    let mut app = App::new();
    let sound = AudioPlayer::bytes(tone(400));
    sound.play();
    let Some(value) = app.run_until(&sound, |value| value.is_initialized) else {
        return;
    };
    assert_eq!(value.duration, Duration::from_millis(400));
    assert_eq!(value.size, incular_core::Size::ZERO);
    let end = app.run_until(&sound, |value| value.is_completed).unwrap();
    assert!(!end.is_playing);
    assert_eq!(end.position, end.duration);

    sound.restart();
    assert!(!sound.value().is_completed);
    app.run_until(&sound, |value| value.is_completed).unwrap();
}

#[test]
fn a_looping_sound_starts_over_and_a_paused_one_seeks() {
    let mut app = App::new();
    let sound = AudioPlayer::bytes(tone(300));
    sound.set_looping(true);
    sound.set_playback_speed(2.);
    sound.play();
    let late = |value: &MediaPlayerValue| value.position > Duration::from_millis(150);
    if app.run_until(&sound, late).is_none() {
        return;
    }
    app.run_until(&sound, |value| value.position < Duration::from_millis(100))
        .unwrap();
    assert!(sound.value().is_playing);

    sound.pause();
    sound.seek_to(Duration::from_millis(250));
    app.run_until(&sound, |value| value.position == Duration::from_millis(250))
        .unwrap();
    sound.stop();
    app.run_until(&sound, |value| value.position.is_zero())
        .unwrap();
}

#[test]
fn what_is_no_sound_fails_with_a_reason() {
    let mut app = App::new();
    let sound = AudioPlayer::file("/nowhere/at all.wav");
    drop(sound.initialize());
    let failed = |value: &MediaPlayerValue| {
        value
            .error
            .as_ref()
            .is_some_and(|error| !error.to_string().contains("GStreamer"))
    };
    if let Some(value) = app.run_until(&sound, failed) {
        assert!(!value.is_initialized);
    }
}
