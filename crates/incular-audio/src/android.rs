//! AAudio, whose own threads ask for sound and bring it.

use crate::{
    AudioCapabilities, AudioRequest, Microphone, MicrophoneInfo, MicrophoneOptions, Playback,
    Source, microphone::Input, playback::Command,
};
use incular_android::native::{activity, with_env};
use incular_platform::{
    CapabilitySupport::Supported,
    device::{DeviceError, DeviceReply, post_to_ui_thread, spawn, spawn_blocking},
    permissions::{self, Permission},
};
use jni::{
    jni_sig, jni_str,
    objects::{JObject, JObjectArray, JString, JValue},
};
use ndk::audio::{
    AudioCallbackResult, AudioDirection, AudioError, AudioFormat, AudioPerformanceMode,
    AudioStream, AudioStreamBuilder,
};
use std::{
    slice,
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
};

pub(crate) const CAPABILITIES: AudioCapabilities = AudioCapabilities {
    record: Supported,
    play: Supported,
};

/// `AudioManager.GET_DEVICES_INPUTS`.
const INPUTS: i32 = 1;
/// `AudioDeviceInfo.TYPE_BUILTIN_MIC`.
const BUILT_IN: i32 = 15;

pub(crate) fn answer(request: AudioRequest) {
    // The futures of `spawn` and `spawn_blocking` only say when the work
    // ended.
    match request {
        AudioRequest::Microphones { reply } => {
            post_to_ui_thread(move || reply.send(microphones()));
        }
        AudioRequest::Listen { options, reply } => drop(spawn(async move {
            let allowed = permissions::request(Permission::Microphone).await;
            match allowed.and_then(|status| status.require(Permission::Microphone)) {
                Ok(()) => post_to_ui_thread(move || listen(options, reply)),
                Err(error) => reply.send(Err(error)),
            }
            Ok(())
        })),
        AudioRequest::Play { source, reply } => drop(spawn_blocking(move || {
            reply.send(play(source));
            Ok(())
        })),
    }
}

fn error(error: AudioError) -> DeviceError {
    match error {
        AudioError::Disconnected | AudioError::Unavailable | AudioError::NoService => {
            DeviceError::Unavailable
        }
        AudioError::NoFreeHandles => DeviceError::Busy,
        other => DeviceError::Platform {
            code: 0,
            message: other.to_string(),
        },
    }
}

/// The names of `AudioDeviceInfo.TYPE_*` for what the user can tell apart.
fn kind(kind: i32) -> Option<&'static str> {
    Some(match kind {
        BUILT_IN => "Built-in microphone",
        3 => "Wired headset",
        11 | 12 | 22 => "USB microphone",
        // The phone line, the radio, what other apps play. Bluetooth headsets
        // hear only during calls, or what an app makes look like one.
        _ => return None,
    })
}

/// Runs on the main thread, where the activity is known. The first is the one
/// that Android prefers.
fn microphones() -> Result<Vec<MicrophoneInfo>, DeviceError> {
    let found = with_env(|env| {
        let Some(activity) = activity(env)? else {
            return Ok(None);
        };
        let audio = env.new_string("audio")?;
        let manager = env
            .call_method(
                &activity,
                jni_str!("getSystemService"),
                jni_sig!("(Ljava/lang/String;)Ljava/lang/Object;"),
                &[JValue::Object(&audio)],
            )?
            .l()?;
        let devices = env
            .call_method(
                &manager,
                jni_str!("getDevices"),
                jni_sig!("(I)[Landroid/media/AudioDeviceInfo;"),
                &[JValue::Int(INPUTS)],
            )?
            .l()?;
        let devices = env.cast_local::<JObjectArray<JObject>>(devices)?;
        let mut found: Vec<MicrophoneInfo> = Vec::new();
        for index in 0..devices.len(env)? {
            let device = devices.get_element(env, index)?;
            let id = env.call_method(&device, jni_str!("getId"), jni_sig!("()I"), &[])?;
            let type_ = env
                .call_method(&device, jni_str!("getType"), jni_sig!("()I"), &[])?
                .i()?;
            let Some(kind) = kind(type_) else {
                continue;
            };
            let product = env
                .call_method(
                    &device,
                    jni_str!("getProductName"),
                    jni_sig!("()Ljava/lang/CharSequence;"),
                    &[],
                )?
                .l()?;
            let product = env
                .call_method(
                    &product,
                    jni_str!("toString"),
                    jni_sig!("()Ljava/lang/String;"),
                    &[],
                )?
                .l()?;
            let product = env.cast_local::<JString>(product)?.try_to_string(env)?;
            // A phone's own microphones have the name of the phone.
            let name = if type_ == BUILT_IN || product.is_empty() {
                kind.to_owned()
            } else {
                product
            };
            found.push(MicrophoneInfo::new(id.i()?.to_string(), name));
        }
        Ok(Some(found))
    })?;
    found.ok_or(DeviceError::Unavailable)
}

/// A stream that its callbacks may outlive for a moment.
///
/// AAudio forbids to close a stream from its own callbacks, so another thread
/// always drops it.
struct Open {
    stream: Option<AudioStream>,
    /// The app let go of it.
    is_closed: bool,
    is_paused: bool,
}

// SAFETY: AAudio's functions may be called from any thread, and the lock
// around this takes care that `close` runs alone.
unsafe impl Send for Open {}

type Shared = Arc<Mutex<Open>>;

fn lock(open: &Mutex<Open>) -> MutexGuard<'_, Open> {
    open.lock().unwrap_or_else(PoisonError::into_inner)
}

fn new_open() -> Shared {
    Arc::new(Mutex::new(Open {
        stream: None,
        is_closed: false,
        is_paused: false,
    }))
}

/// Closes the stream when the app lets go of it.
struct Close(Shared);

impl Drop for Close {
    fn drop(&mut self) {
        let stream = {
            let mut open = lock(&self.0);
            open.is_closed = true;
            open.stream.take()
        };
        // It waits for its callbacks, one of which may have let go of this.
        close(stream);
    }
}

fn close(stream: Option<AudioStream>) {
    struct Closing(AudioStream);
    // SAFETY: as for `Open`.
    unsafe impl Send for Closing {}
    if let Some(stream) = stream.map(Closing) {
        drop(spawn_blocking(move || {
            let stream = stream;
            let _ = stream.0.request_stop();
            drop(stream);
            Ok(())
        }));
    }
}

/// Puts a new stream in the place of the old one, unless the app has let go.
fn keep(open: &Shared, stream: AudioStream) -> Result<(), DeviceError> {
    let mut open = lock(open);
    let old = if open.is_closed {
        Some(stream)
    } else {
        if !open.is_paused {
            stream.request_start().map_err(error)?;
        }
        open.stream.replace(stream)
    };
    drop(open);
    close(old);
    Ok(())
}

fn listen(options: MicrophoneOptions, reply: DeviceReply<Microphone>) {
    let info =
        microphones().and_then(|known| options.choose(known).ok_or(DeviceError::Unavailable));
    drop(spawn_blocking(move || {
        reply.send(info.and_then(|info| open_microphone(info, &options)));
        Ok(())
    }));
}

fn open_microphone(
    info: MicrophoneInfo,
    options: &MicrophoneOptions,
) -> Result<Microphone, DeviceError> {
    let input = Input::new(options);
    let open = new_open();
    keep(&open, recorder(&input, options, &open)?)?;
    Ok(Microphone::new(info, input, Close(open)))
}

fn recorder(
    input: &Input,
    options: &MicrophoneOptions,
    open: &Shared,
) -> Result<AudioStream, DeviceError> {
    let channels = usize::from(options.channels);
    let mut builder = AudioStreamBuilder::new()
        .map_err(error)?
        .direction(AudioDirection::Input)
        .format(AudioFormat::PCM_Float)
        .sample_rate(options.sample_rate.cast_signed())
        .channel_count(options.channels.into());
    // Without a name, Android picks the one that fits.
    if let Some(id) = options.id.as_deref().and_then(|id| id.parse().ok()) {
        builder = builder.device_id(id);
    }
    let heard = input.clone();
    let changed = {
        let (input, options, open) = (input.clone(), options.clone(), Arc::downgrade(open));
        move |cause| microphone_changed(&input, &options, &open, cause)
    };
    builder
        .data_callback(Box::new(move |_, data, frames| {
            let length = usize::try_from(frames).unwrap_or(0) * channels;
            // SAFETY: AAudio hands over that many frames of our format.
            heard.push(unsafe { slice::from_raw_parts(data.cast(), length) });
            AudioCallbackResult::Continue
        }))
        .error_callback(Box::new(move |_, cause| changed(cause)))
        .open_stream()
        .map_err(error)
}

/// Goes on with the microphone that Android wants now, because a headset that
/// comes or goes ends the stream. One that the app chose is gone then.
fn microphone_changed(
    input: &Input,
    options: &MicrophoneOptions,
    open: &Weak<Mutex<Open>>,
    cause: AudioError,
) {
    let Some(open) = open.upgrade() else {
        return;
    };
    let (input, options) = (input.clone(), options.clone());
    drop(spawn_blocking(move || {
        let again = match cause {
            AudioError::Disconnected if options.id.is_none() => {
                recorder(&input, &options, &open).and_then(|stream| keep(&open, stream))
            }
            other => Err(error(other)),
        };
        if let Err(error) = again {
            input.fail(error);
        }
        Ok(())
    }));
}

fn play(source: Source) -> Result<Playback, DeviceError> {
    let playback = source.shared().clone();
    let source = Arc::new(Mutex::new(source));
    let open = new_open();
    keep(&open, speaker(&source, &open)?)?;
    let close = Close(open);
    Ok(Playback::new(playback, move |command| {
        let mut open = lock(&close.0);
        let was_paused = open.is_paused;
        open.is_paused = command == Command::Pause;
        // While the speakers change there is none; the new one looks.
        let Some(stream) = &open.stream else {
            return;
        };
        let result = match command {
            Command::Pause => stream.request_pause(),
            Command::Resume => stream.request_start(),
        };
        // Nobody tells a paused stream that its speakers went away.
        if result.is_err() && command == Command::Resume && was_paused {
            drop(open);
            let (sound, open) = (Arc::downgrade(&source), Arc::downgrade(&close.0));
            speaker_changed(&sound, &open, AudioError::Disconnected);
        }
    }))
}

fn source(source: &Mutex<Source>) -> MutexGuard<'_, Source> {
    source.lock().unwrap_or_else(PoisonError::into_inner)
}

fn speaker(sound: &Arc<Mutex<Source>>, open: &Shared) -> Result<AudioStream, DeviceError> {
    let (rate, channels, latency) = {
        let sound = source(sound);
        (
            sound.sample_rate(),
            sound.channels(),
            i32::try_from(sound.latency_frames()).unwrap_or(i32::MAX),
        )
    };
    let made = sound.clone();
    let changed = {
        let (sound, open) = (Arc::downgrade(sound), Arc::downgrade(open));
        move |cause| speaker_changed(&sound, &open, cause)
    };
    let stream = AudioStreamBuilder::new()
        .map_err(error)?
        .direction(AudioDirection::Output)
        .format(AudioFormat::PCM_Float)
        .sample_rate(rate.cast_signed())
        .channel_count(channels.into())
        .performance_mode(AudioPerformanceMode::LowLatency)
        .buffer_capacity_in_frames(latency.saturating_mul(2))
        .data_callback(Box::new(move |_, data, frames| {
            let length = usize::try_from(frames).unwrap_or(0) * usize::from(channels);
            // SAFETY: AAudio has room for that many frames of our format, and
            // every bit pattern is an `f32`.
            let samples = unsafe { slice::from_raw_parts_mut(data.cast(), length) };
            if source(&made).fill(samples) {
                AudioCallbackResult::Continue
            } else {
                AudioCallbackResult::Stop
            }
        }))
        .error_callback(Box::new(move |_, cause| changed(cause)))
        .open_stream()
        .map_err(error)?;
    // It takes the closest it can.
    let _ = stream.set_buffer_size_in_frames(latency);
    Ok(stream)
}

/// Goes on with the new speakers when a headset comes or goes, which ends the
/// stream.
fn speaker_changed(sound: &Weak<Mutex<Source>>, open: &Weak<Mutex<Open>>, cause: AudioError) {
    let (Some(sound), Some(open)) = (sound.upgrade(), open.upgrade()) else {
        return;
    };
    drop(spawn_blocking(move || {
        let again = match cause {
            AudioError::Disconnected => {
                speaker(&sound, &open).and_then(|stream| keep(&open, stream))
            }
            other => Err(error(other)),
        };
        if let Err(error) = again {
            source(&sound).shared().finish(Err(error));
        }
        Ok(())
    }));
}
