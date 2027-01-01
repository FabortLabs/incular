//! Sound that the app makes while it plays.

use crate::{
    sample_rate,
    samples::{duration_of, frames_in},
};
use incular_platform::device::{DeviceError, DeviceFuture, DeviceReply};
use std::{
    fmt,
    panic::{AssertUnwindSafe, catch_unwind},
    slice::ChunksExactMut,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU32, AtomicU64, Ordering},
    },
    time::Duration,
};

/// How [`play_with`](crate::play_with) plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayOptions {
    sample_rate: u32,
    channels: u16,
    latency: Duration,
}

impl PlayOptions {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            sample_rate: 48_000,
            channels: 2,
            latency: Duration::from_millis(60),
        }
    }

    /// Frames in a second: 48,000 by default, from 8,000 to 96,000.
    #[must_use]
    pub const fn sample_rate(mut self, rate: u32) -> Self {
        self.sample_rate = sample_rate(rate);
        self
    }

    /// One channel in place of two.
    #[must_use]
    pub const fn mono(mut self) -> Self {
        self.channels = 1;
        self
    }

    /// How far ahead of what is heard the sound is made: 60 milliseconds by
    /// default, from 10 to 500. An instrument wants less, and a source that
    /// takes long at times wants more. The hardware adds its own, and a browser
    /// takes at least 100, because it makes the sound between frames.
    #[must_use]
    pub fn latency(mut self, latency: Duration) -> Self {
        self.latency = latency.clamp(Duration::from_millis(10), Duration::from_millis(500));
        self
    }
}

impl Default for PlayOptions {
    fn default() -> Self {
        Self::new()
    }
}

/// The next stretch of sound to make, silent until it is filled.
#[derive(Debug)]
pub struct Sound<'a> {
    samples: &'a mut [f32],
    sample_rate: u32,
    channels: u16,
    /// Frames before this.
    start: u64,
    end: Option<usize>,
}

impl Sound<'_> {
    /// Frames in a second.
    #[must_use]
    pub const fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    #[must_use]
    pub const fn channels(&self) -> u16 {
        self.channels
    }

    #[must_use]
    pub fn frame_count(&self) -> usize {
        self.samples.len() / usize::from(self.channels)
    }

    /// The time of the first frame, counted from the start of the playback.
    #[must_use]
    pub fn start(&self) -> Duration {
        duration_of(self.start, self.sample_rate)
    }

    /// The frames in order, each with a sample for every channel, from -1 to 1.
    pub fn frames(&mut self) -> ChunksExactMut<'_, f32> {
        self.samples.chunks_exact_mut(usize::from(self.channels))
    }

    /// One frame.
    ///
    /// # Panics
    ///
    /// If there are not so many.
    pub fn frame(&mut self, index: usize) -> &mut [f32] {
        let channels = usize::from(self.channels);
        &mut self.samples[index * channels..][..channels]
    }

    /// All samples, with the channels taking turns.
    pub fn samples(&mut self) -> &mut [f32] {
        self.samples
    }

    /// Ends the playback after this many frames of this stretch; 0 ends it
    /// with the last one.
    pub fn end(&mut self, frames: usize) {
        self.end = Some(frames.min(self.frame_count()));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Command {
    Pause,
    Resume,
}

/// Sound that plays. Clones are the same one, which stops when the last is
/// dropped.
#[derive(Clone)]
pub struct Playback(Arc<Inner>);

struct Inner {
    shared: Arc<Shared>,
    /// Takes the commands. Dropping it stops the sound.
    control: Box<dyn Fn(Command) + Send + Sync>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.shared.finish(Ok(()));
    }
}

impl Playback {
    pub(crate) fn new(
        shared: Arc<Shared>,
        control: impl Fn(Command) + Send + Sync + 'static,
    ) -> Self {
        Self(Arc::new(Inner {
            shared,
            control: Box::new(control),
        }))
    }

    /// Stops making sound until [`Self::resume`], which goes on where this
    /// was. What was already made may be skipped.
    pub fn pause(&self) {
        (self.0.control)(Command::Pause);
    }

    pub fn resume(&self) {
        (self.0.control)(Command::Resume);
    }

    /// How loud it plays: 1 as it is made, 0 silent. It changes without a
    /// click.
    pub fn set_volume(&self, volume: f32) {
        let volume = if volume.is_nan() { 1. } else { volume.max(0.) };
        self.0
            .shared
            .volume
            .store(volume.to_bits(), Ordering::Relaxed);
    }

    #[must_use]
    pub fn volume(&self) -> f32 {
        self.0.shared.volume()
    }

    /// How much sound was made so far. What is heard is a little behind.
    #[must_use]
    pub fn position(&self) -> Duration {
        let shared = &self.0.shared;
        duration_of(shared.made.load(Ordering::Relaxed), shared.sample_rate)
    }

    /// Answers when the sound was heard to its [end](Sound::end), or the app
    /// let go of it, and with an error when the system stopped it. This does
    /// not keep it playing.
    pub fn finished(&self) -> DeviceFuture<()> {
        self.0.shared.finished()
    }
}

impl PartialEq for Playback {
    /// Whether both are the same sound.
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl fmt::Debug for Playback {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Playback")
            .field("position", &self.position())
            .field("volume", &self.volume())
            .finish_non_exhaustive()
    }
}

/// What a playback and its system share.
pub(crate) struct Shared {
    sample_rate: u32,
    /// The bits of an `f32`.
    volume: AtomicU32,
    /// In frames.
    made: AtomicU64,
    ended: Mutex<Ended>,
}

#[derive(Default)]
struct Ended {
    result: Option<Result<(), DeviceError>>,
    waiting: Vec<DeviceReply<()>>,
}

impl Shared {
    fn volume(&self) -> f32 {
        f32::from_bits(self.volume.load(Ordering::Relaxed))
    }

    fn lock(&self) -> MutexGuard<'_, Ended> {
        self.ended.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn finished(&self) -> DeviceFuture<()> {
        let mut ended = self.lock();
        if let Some(result) = &ended.result {
            return DeviceFuture::ready(result.clone());
        }
        let (reply, answer) = DeviceFuture::channel();
        ended.waiting.retain(|reply| !reply.is_abandoned());
        ended.waiting.push(reply);
        answer
    }

    /// Only the first call counts.
    pub(crate) fn finish(&self, result: Result<(), DeviceError>) {
        let waiting = {
            let mut ended = self.lock();
            if ended.result.is_some() {
                return;
            }
            ended.result = Some(result.clone());
            std::mem::take(&mut ended.waiting)
        };
        for reply in waiting {
            reply.send(result.clone());
        }
    }
}

type Fill = Box<dyn FnMut(&mut Sound<'_>) + Send>;

/// The app's sound, for the system that plays it, or a [`fake`](crate::fake).
pub struct Source {
    options: PlayOptions,
    fill: Fill,
    shared: Arc<Shared>,
    /// The volume at the end of the last stretch.
    volume: f32,
    /// Silence that still has to follow the end, until what is on its way to
    /// the speaker was heard. In frames.
    tail: Option<usize>,
}

impl Source {
    pub(crate) fn new(options: PlayOptions, fill: Fill) -> Self {
        Self {
            options,
            fill,
            shared: Arc::new(Shared {
                sample_rate: options.sample_rate,
                volume: AtomicU32::new(1_f32.to_bits()),
                made: AtomicU64::new(0),
                ended: Mutex::default(),
            }),
            volume: 1.,
            tail: None,
        }
    }

    /// Frames in a second.
    #[must_use]
    pub const fn sample_rate(&self) -> u32 {
        self.options.sample_rate
    }

    #[must_use]
    pub const fn channels(&self) -> u16 {
        self.options.channels
    }

    /// See [`PlayOptions::latency`].
    #[must_use]
    pub const fn latency(&self) -> Duration {
        self.options.latency
    }

    /// How many frames fit into the latency.
    #[cfg(not(target_os = "windows"))]
    pub(crate) fn latency_frames(&self) -> usize {
        frames_in(self.options.latency, self.options.sample_rate)
    }

    /// Whether the app made the last sound. Then silence follows, for as long
    /// as the caller wants, who finds out when all was heard.
    #[cfg(target_os = "linux")]
    pub(crate) fn is_over(&mut self) -> bool {
        let is_over = self.tail.is_some();
        if is_over {
            self.tail = Some(usize::MAX);
        }
        is_over
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn wait_at_least(&mut self, latency: Duration) {
        self.options.latency = self.options.latency.max(latency);
    }

    pub(crate) const fn shared(&self) -> &Arc<Shared> {
        &self.shared
    }

    /// Makes the next samples, whole frames with the channels taking turns.
    /// Answers `false` once all was heard.
    pub fn fill(&mut self, samples: &mut [f32]) -> bool {
        samples.fill(0.);
        let PlayOptions {
            sample_rate,
            channels,
            latency,
        } = self.options;
        let count = samples.len() / usize::from(channels);
        if let Some(tail) = &mut self.tail {
            *tail = tail.saturating_sub(count);
            if *tail == 0 {
                self.shared.finish(Ok(()));
                return false;
            }
            return true;
        }
        let mut sound = Sound {
            samples: &mut *samples,
            sample_rate,
            channels,
            start: self.shared.made.load(Ordering::Relaxed),
            end: None,
        };
        // It may be called by C, which cannot unwind.
        let filled = catch_unwind(AssertUnwindSafe(|| (self.fill)(&mut sound)));
        let end = sound.end;
        if filled.is_err() {
            samples.fill(0.);
            self.shared.finish(Err(DeviceError::Stopped));
            self.tail = Some(0);
            return false;
        }
        let made = end.unwrap_or(count);
        samples[made * usize::from(channels)..].fill(0.);
        self.shared.made.fetch_add(made as u64, Ordering::Relaxed);
        if end.is_some() {
            // Systems keep up to twice the latency, and some more.
            let heard = latency * 2 + Duration::from_millis(50);
            self.tail = Some(frames_in(heard, sample_rate));
        }
        self.scale(samples, count);
        true
    }

    /// Applies the volume, and moves to a new one step by step.
    fn scale(&mut self, samples: &mut [f32], count: usize) {
        let wanted = self.shared.volume();
        let from = std::mem::replace(&mut self.volume, wanted);
        #[expect(clippy::float_cmp, reason = "exactly 1 changes nothing")]
        if from == 1. && wanted == 1. {
            return;
        }
        #[expect(clippy::cast_precision_loss, reason = "a few thousand frames")]
        let step = (wanted - from) / count.max(1) as f32;
        let mut volume = from;
        for frame in samples.chunks_exact_mut(usize::from(self.options.channels)) {
            volume += step;
            for sample in frame {
                *sample *= volume;
            }
        }
    }
}

impl fmt::Debug for Source {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Source")
            .field("options", &self.options)
            .finish_non_exhaustive()
    }
}
