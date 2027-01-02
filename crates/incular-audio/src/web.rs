//! Web Audio. Its worklet, `worklet.js`, runs on the browser's audio thread
//! and exchanges samples with the page by messages, because the app's memory
//! belongs to the page's thread.

use crate::{
    AudioCapabilities, AudioRequest, Microphone, MicrophoneInfo, MicrophoneOptions, Playback,
    Source, microphone::Input, playback::Command, resample::Resampler,
};
use incular_platform::{
    CapabilitySupport::Supported,
    device::DeviceError,
    permissions::{self, Permission},
};
use js_sys::{Array, Float32Array, Object, Promise, Reflect};
use std::{cell::RefCell, collections::HashMap, time::Duration};
use wasm_bindgen::{JsCast as _, JsValue, closure::Closure};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{
    AudioContext, AudioContextOptions, AudioContextState, AudioWorkletNode,
    AudioWorkletNodeOptions, Blob, BlobPropertyBag, DomException, MediaDeviceInfo, MediaDeviceKind,
    MediaDevices, MediaStream, MediaStreamConstraints, MediaStreamTrack, MessageEvent, Url,
};

pub(crate) const CAPABILITIES: AudioCapabilities = AudioCapabilities {
    record: Supported,
    play: Supported,
};

/// The page draws and runs the app between two messages.
const LEAST_LATENCY: Duration = Duration::from_millis(100);
/// How often `started` looks: for a second in all.
const STARTS: usize = 20;
/// Messages a second.
const PIECES: u32 = 50;

/// What is open. The app's handles name it, because they may move between
/// threads and it may not.
#[derive(Default)]
struct Sessions {
    open: HashMap<u64, Session>,
    next: u64,
}

thread_local! {
    static SESSIONS: RefCell<Sessions> = RefCell::default();
}

struct Session {
    context: Context,
    node: AudioWorkletNode,
    _stream: Option<Stream>,
    _on_message: Closure<dyn FnMut(MessageEvent)>,
    _on_end: Option<Closure<dyn FnMut()>>,
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Ok(port) = self.node.port() {
            port.set_onmessage(None);
        }
        let _ = self.node.disconnect();
    }
}

/// Closes with the last of its users.
struct Context(AudioContext);

impl Drop for Context {
    fn drop(&mut self) {
        // The promise only says when that is done.
        let _ = self.0.close();
    }
}

/// Turns the microphone off.
struct Stream(MediaStream);

impl Drop for Stream {
    fn drop(&mut self) {
        for track in self.0.get_tracks().iter() {
            let track: MediaStreamTrack = track.unchecked_into();
            track.set_onended(None);
            track.stop();
        }
    }
}

/// Ends its session when the app lets go.
struct Close(u64);

impl Drop for Close {
    fn drop(&mut self) {
        let id = self.0;
        // Not at once: this may run inside a message of the session itself.
        spawn_local(async move {
            let session = SESSIONS.with_borrow_mut(|sessions| sessions.open.remove(&id));
            drop(session);
        });
    }
}

fn keep(session: Session) -> Close {
    SESSIONS.with_borrow_mut(|sessions| {
        sessions.next += 1;
        sessions.open.insert(sessions.next, session);
        Close(sessions.next)
    })
}

pub(crate) fn answer(request: AudioRequest) {
    match request {
        AudioRequest::Microphones { reply } => {
            spawn_local(async move { reply.send(microphones().await) });
        }
        AudioRequest::Listen { options, reply } => {
            spawn_local(async move { reply.send(listen(options).await) });
        }
        AudioRequest::Play { source, reply } => {
            // Browsers let a context start only inside the user's click.
            let context = context(Some(source.sample_rate()));
            spawn_local(async move {
                reply.send(match context {
                    Ok(context) => play(context, source).await,
                    Err(error) => Err(error),
                });
            });
        }
    }
}

fn platform_error(error: &JsValue) -> DeviceError {
    let message = match error.dyn_ref::<js_sys::Error>() {
        Some(error) => String::from(error.message()),
        None => match error.dyn_ref::<DomException>() {
            Some(error) => error.message(),
            None => format!("{error:?}"),
        },
    };
    DeviceError::Platform { code: 0, message }
}

fn failed(error: JsValue) -> DeviceError {
    platform_error(&error)
}

/// An object with these properties.
fn object<const N: usize>(properties: [(&str, JsValue); N]) -> Object {
    let object = Object::new();
    for (name, value) in properties {
        // Fails only for objects that are frozen.
        let _ = Reflect::set(&object, &name.into(), &value);
    }
    object
}

/// Browsers hide the microphones from pages that are not served securely.
fn devices() -> Result<MediaDevices, DeviceError> {
    let window = web_sys::window().ok_or(DeviceError::Unavailable)?;
    Reflect::get(&window.navigator(), &"mediaDevices".into())
        .ok()
        .and_then(|devices| devices.dyn_into().ok())
        .ok_or(DeviceError::Unsupported)
}

async fn microphones() -> Result<Vec<MicrophoneInfo>, DeviceError> {
    let found = devices()?.enumerate_devices().map_err(failed)?;
    let found: Array = JsFuture::from(found)
        .await
        .map_err(failed)?
        .unchecked_into();
    Ok(found
        .iter()
        .map(|device| device.unchecked_into::<MediaDeviceInfo>())
        .filter(|device| device.kind() == MediaDeviceKind::Audioinput)
        .map(|device| MicrophoneInfo::new(device.device_id(), device.label()))
        .collect())
}

/// Starts to run.
fn context(sample_rate: Option<u32>) -> Result<Context, DeviceError> {
    let options = AudioContextOptions::new();
    if let Some(rate) = sample_rate {
        #[expect(clippy::cast_precision_loss, reason = "far below 2^24")]
        options.set_sample_rate(rate as f32);
    }
    let context = AudioContext::new_with_context_options(&options).map_err(failed)?;
    let context = Context(context);
    // The promise may never answer; `started` looks at the state.
    let _ = context.0.resume();
    Ok(context)
}

/// Whether the user has clicked or pressed a key on the page yet. `None` from
/// browsers that do not tell.
fn was_touched() -> Option<bool> {
    let navigator = web_sys::window()?.navigator();
    let activation = Reflect::get(&navigator, &"userActivation".into()).ok()?;
    let active = Reflect::get(&activation, &"hasBeenActive".into()).ok()?;
    active.as_bool()
}

/// Waits until the context runs. Browsers that wait for a click instead say
/// nothing, and would keep a sound silent and a microphone deaf.
async fn started(context: &AudioContext) -> Result<(), DeviceError> {
    for _ in 0..STARTS {
        if context.state() == AudioContextState::Running {
            return Ok(());
        }
        let wait = Promise::new(&mut |done, _| {
            if let Some(window) = web_sys::window() {
                let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(&done, 50);
            }
        });
        JsFuture::from(wait).await.map_err(failed)?;
    }
    Err(DeviceError::NeedsUserGesture)
}

async fn load_worklet(context: &AudioContext) -> Result<(), DeviceError> {
    let code = Array::of1(&include_str!("worklet.js").into());
    let kind = BlobPropertyBag::new();
    kind.set_type("text/javascript");
    let code = Blob::new_with_str_sequence_and_options(&code, &kind).map_err(failed)?;
    let address = Url::create_object_url_with_blob(&code).map_err(failed)?;
    let loaded = match context.audio_worklet() {
        Ok(worklet) => worklet.add_module(&address),
        // The page is not served securely.
        Err(_) => return Err(DeviceError::Unsupported),
    };
    let loaded = JsFuture::from(loaded.map_err(failed)?).await;
    let _ = Url::revoke_object_url(&address);
    loaded.map(drop).map_err(failed)
}

fn node(
    context: &AudioContext,
    name: &str,
    channels: u16,
    processor: Object,
) -> Result<AudioWorkletNode, DeviceError> {
    let options = AudioWorkletNodeOptions::new();
    options.set_output_channel_count(&Array::of1(&channels.into()));
    options.set_processor_options(Some(&processor));
    AudioWorkletNode::new_with_options(context, name, &options).map_err(failed)
}

async fn play(context: Context, mut source: Source) -> Result<Playback, DeviceError> {
    if context.0.state() == AudioContextState::Suspended && was_touched() == Some(false) {
        return Err(DeviceError::NeedsUserGesture);
    }
    load_worklet(&context.0).await?;
    started(&context.0).await?;
    source.wait_at_least(LEAST_LATENCY);
    let channels = source.channels();
    let piece = source.sample_rate() / PIECES;
    let processor = object([
        ("channels", channels.into()),
        ("piece", piece.into()),
        ("ahead", (source.latency_frames() as u32).into()),
    ]);
    let node = node(&context.0, "incular-play", channels, processor)?;
    let shared = source.shared().clone();
    let port = node.port().map_err(failed)?;
    let mut samples = vec![0.; piece as usize * usize::from(channels)];
    let mut plays = true;
    let on_message = {
        let port = port.clone();
        Closure::new(move |_: MessageEvent| {
            // The worklet wants one more piece.
            plays = plays && source.fill(&mut samples);
            if plays {
                let _ = port.post_message(&Float32Array::from(&samples[..]));
            }
        })
    };
    port.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
    node.connect_with_audio_node(&context.0.destination())
        .map_err(failed)?;
    let close = keep(Session {
        context,
        node,
        _stream: None,
        _on_message: on_message,
        _on_end: None,
    });
    Ok(Playback::new(shared, move |command| {
        // All of it: the closure would copy the number alone, and let the
        // rest go at once.
        let close = &close;
        SESSIONS.with_borrow(|sessions| {
            if let Some(session) = sessions.open.get(&close.0) {
                let context = &session.context.0;
                let _ = match command {
                    Command::Pause => context.suspend(),
                    Command::Resume => context.resume(),
                };
            }
        });
    }))
}

async fn ask(options: &MicrophoneOptions) -> Result<Stream, DeviceError> {
    // The samples are to be the same as on other systems.
    let audio = object([
        ("echoCancellation", false.into()),
        ("noiseSuppression", false.into()),
        ("autoGainControl", false.into()),
        ("channelCount", options.channels.into()),
    ]);
    if let Some(id) = options.id.as_deref().filter(|id| !id.is_empty()) {
        let exact = object([("exact", id.into())]);
        let _ = Reflect::set(&audio, &"deviceId".into(), &exact);
    }
    let constraints = MediaStreamConstraints::new();
    constraints.set_audio(&audio);
    let error = match devices()?.get_user_media_with_constraints(&constraints) {
        Ok(stream) => match JsFuture::from(stream).await {
            Ok(stream) => return Ok(Stream(stream.unchecked_into())),
            Err(error) => error,
        },
        Err(error) => error,
    };
    let name = error.dyn_ref::<DomException>().map(DomException::name);
    Err(match name.as_deref() {
        Some("NotAllowedError") => {
            // A prompt that was only closed may open again.
            let now = permissions::status(Permission::Microphone).await;
            match now.map(|status| status.require(Permission::Microphone)) {
                Ok(Err(refused)) => refused,
                // The user did allow it: the system or the page does not.
                Ok(Ok(())) | Err(_) => DeviceError::PermissionDenied {
                    permission: Permission::Microphone,
                    can_ask_again: false,
                },
            }
        }
        Some("NotFoundError" | "OverconstrainedError") => DeviceError::Unavailable,
        Some("NotReadableError" | "AbortError") => DeviceError::Busy,
        Some("SecurityError") => DeviceError::Unsupported,
        _ => platform_error(&error),
    })
}

async fn listen(options: MicrophoneOptions) -> Result<Microphone, DeviceError> {
    let stream = ask(&options).await?;
    let track: MediaStreamTrack = stream
        .0
        .get_audio_tracks()
        .get(0)
        .dyn_into()
        .map_err(|_| DeviceError::Unavailable)?;
    let settings: JsValue = track.get_settings().into();
    let id = Reflect::get(&settings, &"deviceId".into()).ok();
    let id = id.and_then(|id| id.as_string()).unwrap_or_default();
    let info = MicrophoneInfo::new(id, track.label());

    // Firefox takes a microphone only at the hardware's own rate.
    let mut context = context(Some(options.sample_rate))?;
    let microphone = match context.0.create_media_stream_source(&stream.0) {
        Ok(microphone) => microphone,
        Err(_) => {
            context = self::context(None)?;
            context
                .0
                .create_media_stream_source(&stream.0)
                .map_err(failed)?
        }
    };
    load_worklet(&context.0).await?;
    started(&context.0).await?;
    let channels = options.channels;
    let processor = object([
        ("channels", channels.into()),
        ("piece", (options.sample_rate / PIECES).into()),
    ]);
    let node = node(&context.0, "incular-record", channels, processor)?;
    let input = Input::new(&options);
    let (from, to) = (
        f64::from(context.0.sample_rate()),
        f64::from(options.sample_rate),
    );
    let mut resampler = (from != to).then(|| Resampler::new(from, to, channels));
    let heard = input.clone();
    let on_message = Closure::new(move |event: MessageEvent| {
        let samples = event.data().unchecked_into::<Float32Array>().to_vec();
        match &mut resampler {
            Some(resampler) => heard.push(&resampler.push(&samples)),
            None => heard.push(&samples),
        }
    });
    let port = node.port().map_err(failed)?;
    port.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
    let pulled = input.clone();
    let on_end: Closure<dyn FnMut()> = Closure::new(move || pulled.fail(DeviceError::Unavailable));
    track.set_onended(Some(on_end.as_ref().unchecked_ref()));
    microphone.connect_with_audio_node(&node).map_err(failed)?;
    // Browsers run only what leads to the speakers. It is silent.
    node.connect_with_audio_node(&context.0.destination())
        .map_err(failed)?;
    let close = keep(Session {
        context,
        node,
        _stream: Some(stream),
        _on_message: on_message,
        _on_end: Some(on_end),
    });
    Ok(Microphone::new(info, input, close))
}
