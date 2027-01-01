//! Records from the microphone, and plays sound that the app makes as it
//! plays, with the same calls on every platform.
//!
//! ```
//! use incular_audio as audio;
//! use incular_platform::device::DeviceError;
//! use std::f32::consts::TAU;
//!
//! async fn hum() -> Result<audio::Playback, DeviceError> {
//!     let mut phase = 0.0;
//!     audio::play(move |sound| {
//!         let step = 220.0 / sound.sample_rate() as f32;
//!         for frame in sound.frames() {
//!             frame.fill((phase * TAU).sin() * 0.2);
//!             phase = (phase + step) % 1.0;
//!         }
//!     })
//!     .await
//! } // Dropping the last `Playback` stops it.
//!
//! async fn listen() -> Result<(), DeviceError> {
//!     let microphone = audio::microphone().await?;
//!     let mut samples = microphone.samples();
//!     while let Some(samples) = samples.try_next().await? {
//!         println!("{}", samples.level());
//!     }
//!     Ok(())
//! }
//! ```
//!
//! Samples are `f32` from -1 to 1, 48,000 a second unless the app asks for
//! another rate, and the system converts what its hardware has. To play a
//! file or a stream, use `AudioPlayer`.
//!
//! The functions need no context and may be called from any thread. A test
//! uses [`TestAudio`] in place of a device.

mod microphone;
mod playback;
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code, reason = "for browsers"))]
mod resample;
mod samples;
#[cfg(any(target_os = "linux", target_os = "windows"))]
mod switch;
#[cfg_attr(target_os = "android", path = "android.rs")]
#[cfg_attr(any(target_os = "ios", target_os = "macos"), path = "apple.rs")]
#[cfg_attr(target_os = "linux", path = "linux.rs")]
#[cfg_attr(target_os = "windows", path = "windows.rs")]
#[cfg_attr(target_arch = "wasm32", path = "web.rs")]
#[cfg_attr(
    not(any(
        target_os = "android",
        target_os = "ios",
        target_os = "macos",
        target_os = "linux",
        target_os = "windows",
        target_arch = "wasm32"
    )),
    path = "unsupported.rs"
)]
mod system;
mod test_audio;

#[cfg(test)]
#[path = "../tests/unit/mod.rs"]
mod tests;

pub use microphone::{Microphone, MicrophoneInfo, MicrophoneOptions, Recording};
pub use playback::{PlayOptions, Playback, Sound, Source};
pub use samples::AudioSamples;
pub use test_audio::TestAudio;

use incular_platform::{
    CapabilitySupport,
    device::{DeviceError, DeviceFuture, DeviceHost, DeviceReply, FakeHost},
};
use std::sync::Once;

/// What the system can do, whether or not this device has a microphone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct AudioCapabilities {
    /// [`microphone`] works.
    pub record: CapabilitySupport,
    /// [`play`] works.
    pub play: CapabilitySupport,
}

/// What this platform can do. Asks neither the device nor the user.
#[must_use]
pub const fn capabilities() -> AudioCapabilities {
    system::CAPABILITIES
}

/// The microphones of this device, the one that [`microphone`] takes first.
/// Never shows a prompt. Browsers tell no names, and maybe only one, before
/// the user has allowed the page to use one.
pub fn microphones() -> DeviceFuture<Vec<MicrophoneInfo>> {
    host().ask(|reply| AudioRequest::Microphones { reply })
}

/// Turns on the system's default microphone. Asks the user for permission if
/// that is still needed.
///
/// Answers [`DeviceError::Unavailable`] without a microphone, and in a browser
/// [`DeviceError::NeedsUserGesture`] if the user has not clicked or pressed a
/// key on the page yet.
pub fn microphone() -> DeviceFuture<Microphone> {
    microphone_with(MicrophoneOptions::new())
}

/// [`microphone`] with options.
pub fn microphone_with(options: MicrophoneOptions) -> DeviceFuture<Microphone> {
    host().ask(|reply| AudioRequest::Listen { options, reply })
}

/// Plays what `fill` puts into each [`Sound`], in stereo, until the
/// [`Playback`] is dropped or [`Sound::end`] is called.
///
/// `fill` runs on a thread of its own, or the page's in a browser, a little
/// ahead of what is heard. It should only compute: waiting for a lock, a file
/// or the network can be heard.
///
/// Browsers play only after the user has clicked or pressed a key on the page,
/// and answer [`DeviceError::NeedsUserGesture`] before. Safari wants this
/// called while the app handles a click, for every sound.
pub fn play(fill: impl FnMut(&mut Sound<'_>) + Send + 'static) -> DeviceFuture<Playback> {
    play_with(PlayOptions::new(), fill)
}

/// [`play`] with options.
pub fn play_with(
    options: PlayOptions,
    fill: impl FnMut(&mut Sound<'_>) + Send + 'static,
) -> DeviceFuture<Playback> {
    let source = Source::new(options, Box::new(fill));
    host().ask(|reply| AudioRequest::Play { source, reply })
}

/// What an application asks of the system, or of a [`fake`].
#[derive(Debug)]
#[non_exhaustive]
pub enum AudioRequest {
    Microphones {
        reply: DeviceReply<Vec<MicrophoneInfo>>,
    },
    Listen {
        options: MicrophoneOptions,
        reply: DeviceReply<Microphone>,
    },
    Play {
        source: Source,
        reply: DeviceReply<Playback>,
    },
}

impl AudioRequest {
    /// Answers with `error`.
    pub fn fail(self, error: DeviceError) {
        match self {
            Self::Microphones { reply } => reply.send(Err(error)),
            Self::Listen { reply, .. } => reply.send(Err(error)),
            Self::Play { reply, .. } => reply.send(Err(error)),
        }
    }
}

static HOST: DeviceHost<AudioRequest> = DeviceHost::new();

fn host() -> &'static DeviceHost<AudioRequest> {
    static INSTALLED: Once = Once::new();
    INSTALLED.call_once(|| HOST.install(system::answer));
    &HOST
}

/// Lets `handler` answer in place of the system until the result is dropped,
/// for tests of what goes wrong. [`TestAudio`] is the way to a device that
/// works.
///
/// ```
/// use incular_audio as audio;
/// use incular_platform::device::DeviceError;
///
/// let _no_microphone = audio::fake(|request| request.fail(DeviceError::Unavailable));
/// ```
///
/// See [`DeviceHost::fake`] for tests that run at the same time.
pub fn fake(handler: impl Fn(AudioRequest) + Send + Sync + 'static) -> FakeHost {
    HOST.fake(handler)
}

/// Rates that every system converts.
const SAMPLE_RATES: std::ops::RangeInclusive<u32> = 8_000..=96_000;

const fn sample_rate(wanted: u32) -> u32 {
    if wanted < *SAMPLE_RATES.start() {
        *SAMPLE_RATES.start()
    } else if wanted > *SAMPLE_RATES.end() {
        *SAMPLE_RATES.end()
    } else {
        wanted
    }
}
