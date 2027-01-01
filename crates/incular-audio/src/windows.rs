//! WASAPI, in the mode that shares the hardware with other apps. A thread for
//! each sound and each open microphone waits for the engine.

use crate::{
    AudioCapabilities, AudioRequest, Microphone, MicrophoneInfo, MicrophoneOptions, Playback,
    Source,
    microphone::Input,
    playback::Command,
    switch::{Switch, Wish, switch},
};
use incular_platform::{
    CapabilitySupport::Supported,
    device::{DeviceError, DeviceReply, spawn, spawn_blocking},
    permissions::{self, Permission},
};
use std::{
    ptr::null_mut,
    slice,
    sync::Once,
    thread,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
        Foundation::{CloseHandle, E_ACCESSDENIED, ERROR_NOT_FOUND, HANDLE, WAIT_OBJECT_0},
        Media::Audio::{
            AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_E_DEVICE_IN_USE, AUDCLNT_E_DEVICE_INVALIDATED,
            AUDCLNT_E_SERVICE_NOT_RUNNING, AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
            AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, DEVICE_STATE_ACTIVE, IAudioCaptureClient,
            IAudioClient, IAudioRenderClient, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator,
            WAVEFORMATEX, eCapture, eConsole, eRender,
        },
        System::{
            Com::{
                CLSCTX_ALL, CoCreateInstance, CoIncrementMTAUsage, CoTaskMemFree, STGM_READ,
                StructuredStorage::PropVariantToStringAlloc,
            },
            Threading::{CreateEventW, WaitForSingleObject},
        },
    },
    core::{Error, HSTRING, Interface, PWSTR, Result as WindowsResult},
};

pub(crate) const CAPABILITIES: AudioCapabilities = AudioCapabilities {
    record: Supported,
    play: Supported,
};

/// `WAVE_FORMAT_IEEE_FLOAT`.
const FLOAT: u16 = 3;
/// How soon a thread notices that nobody wants it any more while the engine
/// says nothing, in milliseconds.
const PATIENCE: u32 = 200;
/// How often a sound looks whether the user chose other speakers.
const LOOK: Duration = Duration::from_millis(500);
/// How long the system may be without speakers while it changes them.
const CHANGE: Duration = Duration::from_secs(2);
/// How much a microphone may keep before the thread reads it.
const HEARD: Duration = Duration::from_millis(100);

pub(crate) fn answer(request: AudioRequest) {
    // The futures of both only say when the work ended.
    match request {
        AudioRequest::Microphones { reply } => drop(spawn_blocking(move || {
            reply.send(microphones().map_err(|cause| error(&cause)));
            Ok(())
        })),
        AudioRequest::Listen { options, reply } => drop(spawn(async move {
            let allowed = permissions::request(Permission::Microphone).await;
            match allowed.and_then(|status| status.require(Permission::Microphone)) {
                Ok(()) => start(move || listen(&options, reply)),
                Err(error) => reply.send(Err(error)),
            }
            Ok(())
        })),
        AudioRequest::Play { source, reply } => start(move || play(source, reply)),
    }
}

/// Without a thread, the dropped reply answers.
fn start(work: impl FnOnce() + Send + 'static) {
    let thread = thread::Builder::new().name("incular-audio".into());
    if let Err(error) = thread.spawn(work) {
        tracing::warn!("cannot start a thread for sound: {error}");
    }
}

fn error(error: &Error) -> DeviceError {
    let code = error.code();
    // Only microphones can be forbidden.
    if code == E_ACCESSDENIED {
        return DeviceError::PermissionDenied {
            permission: Permission::Microphone,
            can_ask_again: false,
        };
    }
    // Another app has it for itself.
    if code == AUDCLNT_E_DEVICE_IN_USE {
        return DeviceError::Busy;
    }
    if code == ERROR_NOT_FOUND.to_hresult()
        || code == AUDCLNT_E_DEVICE_INVALIDATED
        || code == AUDCLNT_E_SERVICE_NOT_RUNNING
    {
        return DeviceError::Unavailable;
    }
    DeviceError::Platform {
        code: code.0.into(),
        message: error.message(),
    }
}

fn enumerator() -> WindowsResult<IMMDeviceEnumerator> {
    static STARTED: Once = Once::new();
    // SAFETY: neither has requirements. The first lets every thread call COM
    // for as long as the app runs; what fails there fails again here.
    unsafe {
        STARTED.call_once(|| _ = CoIncrementMTAUsage());
        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
    }
}

/// Reads a string that the system allocated.
///
/// # Safety
///
/// `text` came from `CoTaskMemAlloc`, and nothing else frees it.
unsafe fn take(text: PWSTR) -> String {
    // SAFETY: the caller's promise.
    unsafe {
        let string = text.to_string().unwrap_or_default();
        CoTaskMemFree(Some(text.0.cast_const().cast()));
        string
    }
}

fn id(device: &IMMDevice) -> WindowsResult<String> {
    // SAFETY: the string is ours.
    unsafe { Ok(take(device.GetId()?)) }
}

fn name(device: &IMMDevice) -> WindowsResult<String> {
    // SAFETY: plain queries; the string is ours.
    unsafe {
        let properties = device.OpenPropertyStore(STGM_READ)?;
        let name = properties.GetValue(&PKEY_Device_FriendlyName)?;
        Ok(take(PropVariantToStringAlloc(&name)?))
    }
}

fn microphones() -> WindowsResult<Vec<MicrophoneInfo>> {
    let enumerator = enumerator()?;
    // SAFETY: plain queries.
    unsafe {
        let default = enumerator.GetDefaultAudioEndpoint(eCapture, eConsole);
        let default = default.and_then(|device| id(&device)).unwrap_or_default();
        let devices = enumerator.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?;
        let mut microphones = Vec::new();
        for index in 0..devices.GetCount()? {
            let device = devices.Item(index)?;
            microphones.push(MicrophoneInfo::new(
                id(&device)?,
                name(&device).unwrap_or_default(),
            ));
        }
        microphones.sort_by_key(|microphone| *microphone.id() != default);
        Ok(microphones)
    }
}

/// Closes its handle.
struct Event(HANDLE);

impl Drop for Event {
    fn drop(&mut self) {
        // SAFETY: this owns it.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// A stream of the engine, on the thread that opened it.
struct Stream<Client> {
    client: IAudioClient,
    service: Client,
    ready: Event,
}

impl<Client: Interface> Stream<Client> {
    fn open(
        device: &str,
        sample_rate: u32,
        channels: u16,
        length: Duration,
    ) -> WindowsResult<Self> {
        let enumerator = enumerator()?;
        let frame = channels * 4;
        let format = WAVEFORMATEX {
            wFormatTag: FLOAT,
            nChannels: channels,
            nSamplesPerSec: sample_rate,
            nAvgBytesPerSec: sample_rate * u32::from(frame),
            nBlockAlign: frame,
            wBitsPerSample: 32,
            cbSize: 0,
        };
        // In units of 100 nanoseconds.
        let length = i64::try_from(length.as_nanos() / 100).unwrap_or(0);
        // SAFETY: the calls are made in the order that WASAPI wants, and the
        // format and the event outlive their use.
        unsafe {
            let device = enumerator.GetDevice(&HSTRING::from(device))?;
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_EVENTCALLBACK
                    | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                    | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                length,
                0,
                &raw const format,
                None,
            )?;
            let ready = Event(CreateEventW(None, false, false, None)?);
            client.SetEventHandle(ready.0)?;
            Ok(Self {
                service: client.GetService()?,
                client,
                ready,
            })
        }
    }

    /// Waits for the engine. `false` says that it was silent for long.
    fn wait(&self) -> bool {
        // SAFETY: a live event.
        unsafe { WaitForSingleObject(self.ready.0, PATIENCE) == WAIT_OBJECT_0 }
    }
}

fn listen(options: &MicrophoneOptions, reply: DeviceReply<Microphone>) {
    let input = Input::new(options);
    let opened = microphones()
        .map_err(|cause| error(&cause))
        .and_then(|known| {
            let info = options.choose(known).ok_or(DeviceError::Unavailable)?;
            let stream = Stream::<IAudioCaptureClient>::open(
                info.id(),
                options.sample_rate,
                options.channels,
                HEARD,
            );
            let stream = stream.map_err(|cause| error(&cause))?;
            // SAFETY: a stream that is ready.
            unsafe { stream.client.Start() }.map_err(|cause| error(&cause))?;
            Ok((info, stream))
        });
    let (info, stream) = match opened {
        Ok(opened) => opened,
        Err(error) => return reply.send(Err(error)),
    };
    let (handle, switch) = switch();
    reply.send(Ok(Microphone::new(info, input.clone(), handle)));
    while switch.wish() != Wish::Stop {
        stream.wait();
        if let Err(cause) = stream.read(&input, options.channels) {
            input.fail(error(&cause));
            break;
        }
    }
    // SAFETY: a live stream.
    let _ = unsafe { stream.client.Stop() };
}

impl Stream<IAudioCaptureClient> {
    /// Hands over all that was heard.
    fn read(&self, input: &Input, channels: u16) -> WindowsResult<()> {
        // SAFETY: the packet is ours between `GetBuffer` and `ReleaseBuffer`,
        // and has as many frames of our format as it says.
        unsafe {
            while self.service.GetNextPacketSize()? > 0 {
                let (mut data, mut frames, mut flags) = (null_mut(), 0, 0);
                self.service.GetBuffer(
                    &raw mut data,
                    &raw mut frames,
                    &raw mut flags,
                    None,
                    None,
                )?;
                let length = frames as usize * usize::from(channels);
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0.cast_unsigned() != 0 || data.is_null() {
                    input.push(&vec![0.; length]);
                } else {
                    // WASAPI aligns packets to frames.
                    input.push(slice::from_raw_parts(data.cast(), length));
                }
                self.service.ReleaseBuffer(frames)?;
            }
        }
        Ok(())
    }
}

/// A stream to the speakers that the user chose last.
struct Output {
    stream: Stream<IAudioRenderClient>,
    /// Which speakers these are.
    id: String,
    /// In frames.
    length: u32,
}

impl Output {
    fn open(source: &Source) -> WindowsResult<Self> {
        let (rate, channels) = (source.sample_rate(), source.channels());
        let id = Self::chosen()?;
        let stream = Stream::open(&id, rate, channels, source.latency())?;
        // SAFETY: a stream that is ready.
        let length = unsafe { stream.client.GetBufferSize()? };
        Ok(Self { stream, id, length })
    }

    /// The speakers that the user chose last. WASAPI leaves it to the app to
    /// follow them.
    fn chosen() -> WindowsResult<String> {
        // SAFETY: a plain query.
        id(&unsafe { enumerator()?.GetDefaultAudioEndpoint(eRender, eConsole)? })
    }

    /// Fills the room there is. Answers `false` once all was heard.
    fn write(&self, source: &mut Source) -> WindowsResult<bool> {
        // SAFETY: the memory is ours between `GetBuffer` and `ReleaseBuffer`,
        // and has room for as many frames as were asked for. Every bit
        // pattern is an `f32`.
        unsafe {
            let room = self.length - self.stream.client.GetCurrentPadding()?;
            if room == 0 {
                return Ok(true);
            }
            let data = self.stream.service.GetBuffer(room)?;
            let length = room as usize * usize::from(source.channels());
            let goes_on = source.fill(slice::from_raw_parts_mut(data.cast(), length));
            self.stream.service.ReleaseBuffer(room, 0)?;
            Ok(goes_on)
        }
    }
}

fn play(mut source: Source, reply: DeviceReply<Playback>) {
    let output = match Output::open(&source) {
        Ok(output) => output,
        Err(cause) => return reply.send(Err(error(&cause))),
    };
    let (handle, switch) = switch();
    let playback = Playback::new(source.shared().clone(), move |command| {
        handle.set(match command {
            Command::Pause => Wish::Pause,
            Command::Resume => Wish::Run,
        });
    });
    reply.send(Ok(playback));
    let mut output = Some(output);
    let mut lost_at = Instant::now();
    loop {
        let result = match &output {
            Some(output) => run(&mut source, &switch, output),
            None => Output::open(&source).map(|new| {
                output = Some(new);
                Ended::NotYet
            }),
        };
        match result {
            Ok(Ended::ByItself) => return,
            Ok(Ended::NotYet) => lost_at = Instant::now(),
            // They were unplugged, or the user chose others.
            Err(cause) if output.is_some() && cause.code() == AUDCLNT_E_DEVICE_INVALIDATED => {
                output = None;
                lost_at = Instant::now();
            }
            // The next ones may take a moment.
            Err(_) if output.is_none() && lost_at.elapsed() < CHANGE => {
                if switch.wish() == Wish::Stop {
                    return;
                }
                thread::sleep(Duration::from_millis(100));
            }
            Err(cause) => return source.shared().finish(Err(error(&cause))),
        }
    }
}

/// Whether a sound is over, or the app let go of it.
enum Ended {
    NotYet,
    ByItself,
}

fn run(source: &mut Source, switch: &Switch, output: &Output) -> WindowsResult<Ended> {
    let client = output.stream.client.clone();
    let mut looked_at = Instant::now();
    // SAFETY: a live stream. Starting and stopping keep what it has.
    unsafe {
        output.write(source)?;
        client.Start()?;
        loop {
            if switch.wish() != Wish::Run {
                client.Stop()?;
                if !switch.wait() {
                    return Ok(Ended::ByItself);
                }
                client.Start()?;
            }
            output.stream.wait();
            if !output.write(source)? {
                client.Stop()?;
                return Ok(Ended::ByItself);
            }
            if looked_at.elapsed() > LOOK {
                looked_at = Instant::now();
                if Output::chosen().is_ok_and(|chosen| chosen != output.id) {
                    let _ = client.Stop();
                    return Err(AUDCLNT_E_DEVICE_INVALIDATED.into());
                }
            }
        }
    }
}
