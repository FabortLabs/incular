//! An open microphone.

use crate::{
    AudioSamples, sample_rate,
    samples::{duration_of, level},
};
use incular_platform::device::{
    DeviceError, DeviceEventSender, DeviceEvents, DeviceFuture, DeviceReply,
};
use std::{
    any::Any,
    fmt,
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
    time::Duration,
};

/// How many pieces of samples a second there are.
const PIECES: u32 = 50;
/// How many pieces wait for a slow reader: ten seconds.
const WAITING: usize = 500;

/// One microphone of the device.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MicrophoneInfo {
    id: String,
    name: String,
}

impl MicrophoneInfo {
    /// For a [`TestAudio`](crate::TestAudio).
    #[must_use]
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
        }
    }

    /// Names the microphone for [`MicrophoneOptions::microphone`]. It stays the
    /// same the next time the app runs, but not on Android.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    /// What to call it in a menu. Empty where a browser does not tell yet.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
}

/// How [`microphone_with`](crate::microphone_with) records.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MicrophoneOptions {
    pub(crate) id: Option<String>,
    pub(crate) sample_rate: u32,
    pub(crate) channels: u16,
}

impl MicrophoneOptions {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            id: None,
            sample_rate: 48_000,
            channels: 1,
        }
    }

    /// The microphone with this [`MicrophoneInfo::id`], and no other: without
    /// it the answer is [`DeviceError::Unavailable`], and it ends when someone
    /// pulls its plug.
    #[must_use]
    pub fn microphone(mut self, id: impl Into<String>) -> Self {
        self.id = Some(id.into());
        self
    }

    /// Samples in a second: 48,000 by default, from 8,000 to 96,000. Speech
    /// recognition often wants 16,000.
    #[must_use]
    pub const fn sample_rate(mut self, rate: u32) -> Self {
        self.sample_rate = sample_rate(rate);
        self
    }

    /// Two channels in place of one. A microphone that has only one fills both
    /// with it.
    #[must_use]
    pub const fn stereo(mut self) -> Self {
        self.channels = 2;
        self
    }

    /// Takes the microphone that these options mean out of `microphones`.
    pub(crate) fn choose(&self, mut microphones: Vec<MicrophoneInfo>) -> Option<MicrophoneInfo> {
        let index = match &self.id {
            Some(id) => microphones.iter().position(|known| known.id == *id)?,
            None => 0,
        };
        (index < microphones.len()).then(|| microphones.swap_remove(index))
    }
}

impl Default for MicrophoneOptions {
    fn default() -> Self {
        Self::new()
    }
}

/// An open microphone. Clones are the same one, which turns off when the last
/// is dropped.
///
/// Phones silence it while another app is on the screen, unless the app
/// declares that it records in the background.
#[derive(Clone)]
pub struct Microphone(Arc<Inner>);

struct Inner {
    info: MicrophoneInfo,
    input: Input,
    /// Turns the microphone off when it is dropped.
    _open: Box<dyn Any + Send + Sync>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.input.finish(End::Closed);
    }
}

impl Microphone {
    /// `open` turns the microphone off when it is dropped.
    pub(crate) fn new(info: MicrophoneInfo, input: Input, open: impl Any + Send + Sync) -> Self {
        Self(Arc::new(Inner {
            info,
            input,
            _open: Box::new(open),
        }))
    }

    #[must_use]
    pub fn info(&self) -> &MicrophoneInfo {
        &self.0.info
    }

    #[must_use]
    pub fn sample_rate(&self) -> u32 {
        self.0.input.0.sample_rate
    }

    #[must_use]
    pub fn channels(&self) -> u16 {
        self.0.input.0.channels
    }

    /// What it hears from now on, in pieces of 20 milliseconds. Up to ten
    /// seconds wait for a slow reader; then the oldest are
    /// [lost](DeviceEvents::lost).
    ///
    /// Ends with the microphone, with an error if it stopped by itself. It does
    /// not keep the microphone on.
    pub fn samples(&self) -> DeviceEvents<AudioSamples> {
        self.0.input.samples()
    }

    /// Keeps all that it hears from now on in memory, until
    /// [`Recording::finish`]. A minute in one channel takes 11 MB; use
    /// [`Self::samples`] to write long recordings away as they come.
    pub fn record(&self) -> Recording {
        Recording {
            kept: self.0.input.record(),
            microphone: self.clone(),
        }
    }

    /// How loud the last 20 milliseconds were, from 0 to 1, for a meter.
    #[must_use]
    pub fn level(&self) -> f32 {
        self.0.input.lock().level
    }

    /// Answers when the microphone stops by itself, with the reason, such as
    /// that someone pulled its plug. Answers `Ok` when the app lets go of it,
    /// which this does not prevent.
    pub fn stopped(&self) -> DeviceFuture<()> {
        self.0.input.stopped()
    }
}

impl PartialEq for Microphone {
    /// Whether both are the same open microphone.
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl fmt::Debug for Microphone {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("Microphone")
            .field(self.info())
            .finish()
    }
}

/// What a [`Microphone`] hears, kept in memory. It keeps the microphone on.
/// Dropping it throws the samples away.
#[must_use = "dropping this throws the recording away"]
pub struct Recording {
    kept: Arc<Mutex<Vec<f32>>>,
    microphone: Microphone,
}

impl Recording {
    /// What was recorded so far.
    #[must_use]
    pub fn duration(&self) -> Duration {
        let channels = usize::from(self.microphone.channels());
        let frames = kept(&self.kept).len() / channels;
        duration_of(frames as u64, self.microphone.sample_rate())
    }

    /// Ends the recording. If the microphone stopped by itself, this has what
    /// came before.
    #[must_use]
    pub fn finish(self) -> AudioSamples {
        let samples = std::mem::take(&mut *kept(&self.kept));
        AudioSamples::new(
            self.microphone.sample_rate(),
            self.microphone.channels(),
            samples,
        )
    }
}

impl fmt::Debug for Recording {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Recording")
            .field("duration", &self.duration())
            .finish_non_exhaustive()
    }
}

fn kept(samples: &Mutex<Vec<f32>>) -> MutexGuard<'_, Vec<f32>> {
    samples.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Where a system puts what a microphone hears.
#[derive(Clone)]
pub(crate) struct Input(Arc<Shared>);

struct Shared {
    sample_rate: u32,
    channels: u16,
    state: Mutex<State>,
}

struct State {
    end: End,
    /// Less than a piece.
    pending: Vec<f32>,
    /// Frames before `pending`.
    heard: u64,
    level: f32,
    listeners: Vec<DeviceEventSender<AudioSamples>>,
    recordings: Vec<Weak<Mutex<Vec<f32>>>>,
    waiting: Vec<DeviceReply<()>>,
}

pub(crate) enum End {
    NotYet,
    Closed,
    Failed(DeviceError),
}

impl End {
    fn error(&self) -> Option<DeviceError> {
        match self {
            Self::Failed(error) => Some(error.clone()),
            Self::NotYet | Self::Closed => None,
        }
    }
}

impl Input {
    pub(crate) fn new(options: &MicrophoneOptions) -> Self {
        Self(Arc::new(Shared {
            sample_rate: options.sample_rate,
            channels: options.channels,
            state: Mutex::new(State {
                end: End::NotYet,
                pending: Vec::new(),
                heard: 0,
                level: 0.,
                listeners: Vec::new(),
                recordings: Vec::new(),
                waiting: Vec::new(),
            }),
        }))
    }

    pub(crate) fn is_same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes whole frames, however many, from one thread at a time.
    pub(crate) fn push(&self, samples: &[f32]) {
        let (pieces, listeners) = {
            let mut state = self.lock();
            if !matches!(state.end, End::NotYet) {
                return;
            }
            state.recordings.retain(|recording| {
                let Some(recording) = recording.upgrade() else {
                    return false;
                };
                kept(&recording).extend_from_slice(samples);
                true
            });
            state.pending.extend_from_slice(samples);
            let pieces = self.pieces(&mut state);
            if pieces.is_empty() {
                return;
            }
            state.listeners.retain(|listener| !listener.is_abandoned());
            (pieces, std::mem::take(&mut state.listeners))
        };
        // Not under the lock: a listener that is woken may call back.
        for piece in pieces {
            for listener in &listeners {
                listener.send(piece.clone());
            }
        }
        let mut state = self.lock();
        if matches!(state.end, End::NotYet) {
            state.listeners.extend(listeners);
        } else {
            // It ended meanwhile, and nobody else would tell them.
            let error = state.end.error();
            drop(state);
            end(listeners, error.as_ref());
        }
    }

    /// Cuts the whole pieces off `pending`.
    fn pieces(&self, state: &mut State) -> Vec<AudioSamples> {
        let Shared {
            sample_rate,
            channels,
            ..
        } = *self.0;
        let frames = (sample_rate / PIECES) as usize;
        let length = frames * usize::from(channels);
        let whole = state.pending.len() - state.pending.len() % length;
        if whole == 0 {
            return Vec::new();
        }
        state.level = level(&state.pending[whole - length..whole]);
        let start = state.heard;
        state.heard += (whole / usize::from(channels)) as u64;
        if state.listeners.is_empty() {
            state.pending.drain(..whole);
            return Vec::new();
        }
        let pieces = state.pending[..whole].chunks_exact(length).enumerate();
        let pieces = pieces
            .map(|(index, piece)| {
                let start = start + (index * frames) as u64;
                AudioSamples::new(sample_rate, channels, piece)
                    .starting_at(duration_of(start, sample_rate))
            })
            .collect();
        state.pending.drain(..whole);
        pieces
    }

    fn samples(&self) -> DeviceEvents<AudioSamples> {
        let mut state = self.lock();
        if let End::Failed(error) = &state.end {
            return DeviceEvents::failed(error.clone());
        }
        let (sender, samples) = DeviceEvents::channel(WAITING);
        state.listeners.push(sender);
        samples
    }

    fn record(&self) -> Arc<Mutex<Vec<f32>>> {
        let recording = Arc::default();
        self.lock().recordings.push(Arc::downgrade(&recording));
        recording
    }

    fn stopped(&self) -> DeviceFuture<()> {
        let mut state = self.lock();
        if let End::Failed(error) = &state.end {
            return DeviceFuture::ready(Err(error.clone()));
        }
        let (reply, answer) = DeviceFuture::channel();
        state.waiting.retain(|reply| !reply.is_abandoned());
        state.waiting.push(reply);
        answer
    }

    /// The microphone ended by itself. Only the first call counts.
    pub(crate) fn fail(&self, error: DeviceError) {
        self.finish(End::Failed(error));
    }

    fn finish(&self, how: End) {
        let error = how.error();
        let (listeners, waiting) = {
            let mut state = self.lock();
            if !matches!(state.end, End::NotYet) {
                return;
            }
            state.end = how;
            state.level = 0.;
            (
                std::mem::take(&mut state.listeners),
                std::mem::take(&mut state.waiting),
            )
        };
        end(listeners, error.as_ref());
        for reply in waiting {
            reply.send(error.clone().map_or(Ok(()), Err));
        }
    }
}

fn end(listeners: Vec<DeviceEventSender<AudioSamples>>, error: Option<&DeviceError>) {
    for listener in listeners {
        if let Some(error) = error {
            listener.fail(error.clone());
        }
    }
}
