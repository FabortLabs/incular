//! A microphone and a speaker without a device.

use crate::{
    AudioRequest, AudioSamples, Microphone, MicrophoneInfo, MicrophoneOptions, Playback, Source,
    fake, microphone::Input, playback::Command, samples::frames_in,
};
use incular_platform::device::{DeviceError, FakeHost};
use std::{
    fmt,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

/// The only microphone and speaker there are until this is dropped, for tests.
/// The app needs no permission. It hears what the test says, and time passes
/// for its sounds only while the test listens.
///
/// ```
/// use incular_audio::{self as audio, TestAudio};
/// use std::time::Duration;
///
/// # async fn test() -> Result<(), incular_platform::device::DeviceError> {
/// let test = TestAudio::new();
/// let microphone = audio::microphone().await?;
/// let recording = microphone.record();
/// test.say(&[0.5; 480]);
/// let recorded = recording.finish();
/// assert_eq!(recorded.duration(), Duration::from_millis(10));
///
/// let playback = audio::play(recorded.source()).await?;
/// let heard = test.hear(Duration::from_millis(20));
/// assert_eq!(heard.samples()[0], 0.5);
/// # drop(playback);
/// # Ok(())
/// # }
/// ```
///
/// Use [`fake`] for a device that has no microphone, or a user who refuses.
pub struct TestAudio {
    state: Arc<Mutex<State>>,
    _host: FakeHost,
}

#[derive(Default)]
struct State {
    inputs: Vec<Input>,
    playing: Vec<Playing>,
    next: u64,
}

struct Playing {
    id: u64,
    is_paused: bool,
    source: Arc<Mutex<Source>>,
}

type Shared = Arc<Mutex<State>>;

fn lock<T>(state: &Mutex<T>) -> MutexGuard<'_, T> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Runs when the app lets go.
struct Close<F: Fn()>(F);

impl<F: Fn()> Drop for Close<F> {
    fn drop(&mut self) {
        (self.0)();
    }
}

impl TestAudio {
    #[must_use]
    pub fn new() -> Self {
        let state = Shared::default();
        let shared = state.clone();
        let info = || vec![MicrophoneInfo::new("test", "Test microphone")];
        let host = fake(move |request| match request {
            AudioRequest::Microphones { reply } => reply.send(Ok(info())),
            AudioRequest::Listen { options, reply } => {
                let info = options.choose(info()).ok_or(DeviceError::Unavailable);
                reply.send(info.map(|info| listen(&shared, info, &options)));
            }
            AudioRequest::Play { source, reply } => reply.send(Ok(play(&shared, source))),
        });
        Self { state, _host: host }
    }

    /// Whether the app has the microphone on.
    #[must_use]
    pub fn is_listening(&self) -> bool {
        !lock(&self.state).inputs.is_empty()
    }

    /// How many sounds play, those that are paused included.
    #[must_use]
    pub fn playing(&self) -> usize {
        lock(&self.state).playing.len()
    }

    /// Lets the app's microphone hear these samples, which have the rate and
    /// the channels that it asked for. Does nothing while the microphone is
    /// off.
    pub fn say(&self, samples: &[f32]) {
        let inputs = lock(&self.state).inputs.clone();
        for input in inputs {
            input.push(samples);
        }
    }

    /// Lets all sounds play for `time`, and returns them mixed, in stereo with
    /// 48,000 frames a second. A sound of another rate is left out.
    pub fn hear(&self, time: Duration) -> AudioSamples {
        const RATE: u32 = 48_000;
        let sources: Vec<_> = lock(&self.state)
            .playing
            .iter()
            .filter(|playing| !playing.is_paused)
            .map(|playing| (playing.id, playing.source.clone()))
            .collect();
        let mut heard = vec![0.; frames_in(time, RATE) * 2];
        for (id, source) in sources {
            let mut source = lock(&source);
            let channels = usize::from(source.channels());
            let count = frames_in(time, source.sample_rate());
            let mut samples = vec![0.; count * channels];
            // 10 milliseconds at a time, as a device would.
            let piece = (source.sample_rate() / 100) as usize * channels;
            let mut plays = true;
            for piece in samples.chunks_mut(piece) {
                plays = plays && source.fill(piece);
            }
            let has_rate = source.sample_rate() == RATE;
            drop(source);
            if !plays {
                self.remove(id);
            }
            if has_rate {
                for (heard, frame) in heard
                    .as_chunks_mut::<2>()
                    .0
                    .iter_mut()
                    .zip(samples.chunks_exact(channels))
                {
                    heard[0] += frame[0];
                    heard[1] += frame[channels - 1];
                }
            }
        }
        AudioSamples::new(RATE, 2, heard)
    }

    fn remove(&self, id: u64) {
        lock(&self.state).playing.retain(|playing| playing.id != id);
    }

    /// Stops the microphone and the sounds with `error`, as when someone pulls
    /// a plug.
    pub fn fail(&self, error: DeviceError) {
        let (inputs, playing) = {
            let mut state = lock(&self.state);
            (
                std::mem::take(&mut state.inputs),
                std::mem::take(&mut state.playing),
            )
        };
        for input in inputs {
            input.fail(error.clone());
        }
        for playing in playing {
            lock(&playing.source).shared().finish(Err(error.clone()));
        }
    }
}

fn listen(state: &Shared, info: MicrophoneInfo, options: &MicrophoneOptions) -> Microphone {
    let input = Input::new(options);
    lock(state).inputs.push(input.clone());
    let close = {
        let (state, input) = (state.clone(), input.clone());
        Close(move || lock(&state).inputs.retain(|open| !open.is_same(&input)))
    };
    Microphone::new(info, input, close)
}

fn play(state: &Shared, source: Source) -> Playback {
    let shared = source.shared().clone();
    let id = {
        let mut state = lock(state);
        state.next += 1;
        let id = state.next;
        state.playing.push(Playing {
            id,
            is_paused: false,
            source: Arc::new(Mutex::new(source)),
        });
        id
    };
    let close = {
        let state = state.clone();
        Close(move || {
            let gone = {
                let mut state = lock(&state);
                let place = state.playing.iter().position(|playing| playing.id == id);
                place.map(|place| state.playing.swap_remove(place))
            };
            // What the app's closure holds may use the state.
            drop(gone);
        })
    };
    let state = state.clone();
    Playback::new(shared, move |command| {
        let _ = &close;
        let mut state = lock(&state);
        if let Some(playing) = state.playing.iter_mut().find(|playing| playing.id == id) {
            playing.is_paused = command == Command::Pause;
        }
    })
}

impl Default for TestAudio {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for TestAudio {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("TestAudio")
            .field("is_listening", &self.is_listening())
            .field("playing", &self.playing())
            .finish()
    }
}
