//! What an app does with sound, with a test's device in place of a real one.

use incular_audio::{self as audio, AudioSamples, MicrophoneOptions, PlayOptions, TestAudio};
use incular_platform::device::DeviceError;
use pollster::block_on;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

const TENTH: Duration = Duration::from_millis(100);

/// Counts up by a thousandth each frame.
fn ramp(length: usize) -> Vec<f32> {
    (0..length).map(|index| index as f32 / 1_000.).collect()
}

#[test]
fn samples_come_in_whole_pieces_with_their_time() {
    let test = TestAudio::new();
    let microphone = block_on(audio::microphone()).unwrap();
    let mut pieces = microphone.samples();
    // 20 milliseconds are 960 frames.
    let heard = ramp(2_000);
    test.say(&heard[..700]);
    test.say(&heard[700..]);
    for index in 0..2 {
        let piece = block_on(pieces.try_next()).unwrap().unwrap();
        assert_eq!(piece.samples(), &heard[index * 960..][..960]);
        assert_eq!(piece.start(), Duration::from_millis(20) * index as u32);
    }
    drop(microphone);
    assert!(!test.is_listening());
    // The rest was less than a piece.
    assert_eq!(block_on(pieces.try_next()), Ok(None));
}

#[test]
fn a_slow_reader_loses_the_oldest() {
    let test = TestAudio::new();
    let microphone = block_on(audio::microphone()).unwrap();
    let mut pieces = microphone.samples();
    test.say(&vec![0.; 960 * 503]);
    let first = block_on(pieces.try_next()).unwrap().unwrap();
    assert_eq!(
        (pieces.lost(), first.start()),
        (3, Duration::from_millis(60))
    );
}

#[test]
fn a_recording_keeps_everything_and_the_microphone_on() {
    let test = TestAudio::new();
    let options = MicrophoneOptions::new().sample_rate(16_000).stereo();
    let microphone = block_on(audio::microphone_with(options)).unwrap();
    test.say(&[1.; 32]);
    let recording = microphone.record();
    drop(microphone);
    assert!(test.is_listening());
    let heard = ramp(3_200);
    heard.chunks(100).for_each(|piece| test.say(piece));
    assert_eq!(recording.duration(), TENTH);
    let recorded = recording.finish();
    assert!(!test.is_listening());
    assert_eq!(recorded.samples(), heard);
    assert_eq!((recorded.sample_rate(), recorded.channels()), (16_000, 2));
    assert_eq!(recorded.duration(), TENTH);
}

#[test]
fn a_pulled_plug_reaches_everyone() {
    let test = TestAudio::new();
    let microphone = block_on(audio::microphone()).unwrap();
    let playback = block_on(audio::play(|_| {})).unwrap();
    let (mut pieces, stopped, finished) = (
        microphone.samples(),
        microphone.stopped(),
        playback.finished(),
    );
    let recording = microphone.record();
    test.say(&[0.5; 960]);
    assert_eq!(microphone.level(), 0.5);
    test.fail(DeviceError::Unavailable);
    let gone = Err(DeviceError::Unavailable);
    assert_eq!(block_on(stopped), gone);
    assert_eq!(block_on(finished), gone);
    assert_eq!(block_on(microphone.stopped()), gone);
    assert!(block_on(pieces.try_next()).unwrap().is_some());
    assert_eq!(block_on(pieces.try_next()), Err(DeviceError::Unavailable));
    assert_eq!(microphone.level(), 0.);
    // What was heard before is not lost.
    assert_eq!(recording.finish().frame_count(), 960);

    // The old handle does not end the new one.
    let _again = block_on(audio::microphone()).unwrap();
    drop(microphone);
    assert!(test.is_listening());
}

#[test]
fn options_find_the_microphone() {
    let _test = TestAudio::new();
    let known = block_on(audio::microphones()).unwrap();
    let open = |id: &str| {
        let options = MicrophoneOptions::new().microphone(id);
        block_on(audio::microphone_with(options)).map(|open| open.info().clone())
    };
    assert_eq!(open(known[0].id()), Ok(known[0].clone()));
    assert_eq!(open("other"), Err(DeviceError::Unavailable));
}

#[test]
fn a_sound_ends_where_it_says_and_was_heard() {
    let test = TestAudio::new();
    let samples = AudioSamples::new(48_000, 1, ramp(1_000));
    let playback = block_on(audio::play(samples.source())).unwrap();
    let finished = playback.finished();
    let heard = test.hear(TENTH);
    let left: Vec<f32> = heard.samples().iter().copied().step_by(2).collect();
    assert_eq!(left[..1_000], ramp(1_000));
    assert!(left[1_000..].iter().all(|sample| *sample == 0.));
    assert_eq!(playback.position(), samples.duration());
    // The system still has it on its way to the speaker.
    assert_eq!(test.playing(), 1);
    test.hear(TENTH * 2);
    assert_eq!(test.playing(), 0);
    assert_eq!(block_on(finished), Ok(()));
}

#[test]
fn samples_of_another_rate_keep_their_length_and_pitch() {
    let test = TestAudio::new();
    let samples = AudioSamples::new(24_000, 2, [0.25, -0.25].repeat(2_400));
    let _playback = block_on(audio::play(samples.source())).unwrap();
    let heard = test.hear(TENTH * 2);
    assert_eq!(heard.samples()[..4], [0.25, -0.25, 0.25, -0.25]);
    let sounds = heard.samples().iter().filter(|sample| **sample != 0.);
    assert_eq!(sounds.count(), 4_800 * 2);
}

#[test]
fn volume_changes_step_by_step() {
    let test = TestAudio::new();
    let options = PlayOptions::new().mono();
    let playback = audio::play_with(options, |sound| sound.samples().fill(1.));
    let playback = block_on(playback).unwrap();
    assert_eq!(test.hear(TENTH).samples()[0], 1.);
    playback.set_volume(0.5);
    let heard = test.hear(TENTH);
    let steps = heard
        .samples()
        .windows(4)
        .map(|pair| (pair[0] - pair[2]).abs());
    assert!(steps.fold(0., f32::max) < 0.01);
    assert_eq!(*heard.samples().last().unwrap(), 0.5);
}

#[test]
fn a_pause_holds_the_sound_and_a_drop_ends_it() {
    let test = TestAudio::new();
    let playback = block_on(audio::play(|sound| sound.samples().fill(0.5))).unwrap();
    playback.pause();
    assert_eq!(test.hear(TENTH).level(), 0.);
    assert_eq!(playback.position(), Duration::ZERO);
    playback.resume();
    assert_eq!(test.hear(TENTH).level(), 0.5);
    let (other, finished) = (playback.clone(), playback.finished());
    drop(playback);
    assert_eq!(test.playing(), 1);
    drop(other);
    assert_eq!(test.playing(), 0);
    assert_eq!(block_on(finished), Ok(()));
}

#[test]
fn a_closure_that_panics_ends_only_its_sound() {
    let test = TestAudio::new();
    let bad = block_on(audio::play(|_| panic!("a mistake"))).unwrap();
    let _good = block_on(audio::play(|sound| sound.samples().fill(0.5))).unwrap();
    assert_eq!(test.hear(TENTH).level(), 0.5);
    assert_eq!(block_on(bad.finished()), Err(DeviceError::Stopped));
    assert_eq!(test.playing(), 1);
}

#[test]
fn whole_numbers_come_back_as_they_were() {
    let whole = [i16::MIN, -1, 0, 1, i16::MAX];
    let samples = AudioSamples::from_i16(8_000, 1, &whole);
    assert_eq!(samples.to_i16(), whole);
    assert_eq!(
        AudioSamples::new(8_000, 1, [2., -2.]).to_i16(),
        [i16::MAX, i16::MIN]
    );
}

/// A server that is not there must be an answer, and so must one that is.
#[cfg(target_os = "linux")]
#[test]
fn a_real_system_answers() {
    use incular_platform::device::{BackgroundWork, install_background};

    install_background(|work| {
        std::thread::spawn(|| match work {
            BackgroundWork::Future(future) => block_on(future),
            BackgroundWork::Blocking(work) => work(),
            BackgroundWork::Sleep(duration, reply) => {
                std::thread::sleep(duration);
                reply.send(Ok(()));
            }
        });
    });
    let was_filled = Arc::new(AtomicBool::new(false));
    let filled = was_filled.clone();
    let playback = block_on(audio::play(move |sound| {
        filled.store(true, Ordering::Relaxed);
        sound.end(0);
    }));
    match playback {
        Ok(playback) => {
            assert_eq!(block_on(playback.finished()), Ok(()));
            assert!(was_filled.load(Ordering::Relaxed));
        }
        Err(error) => assert_eq!(error, DeviceError::Unavailable),
    }
    if let Err(error) = block_on(audio::microphones()) {
        assert_eq!(error, DeviceError::Unavailable);
    }
}
