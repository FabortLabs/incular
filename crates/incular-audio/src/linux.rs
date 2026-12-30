//! PulseAudio, which PipeWire answers for too. A thread for each sound and
//! each open microphone waits for the server.

mod pulse;

use crate::{
    AudioCapabilities, AudioRequest, Microphone, MicrophoneInfo, MicrophoneOptions, Playback,
    Source,
    microphone::Input,
    playback::Command,
    samples::frames_in,
    switch::{Switch, Wish, switch},
};
use incular_platform::{
    CapabilitySupport::Supported,
    device::{DeviceError, DeviceReply, spawn_blocking},
    permissions::Permission,
};
use pulse::{Direction, Error, Format, Pulse, Stream};
use std::{thread, time::Duration};

pub(crate) const CAPABILITIES: AudioCapabilities = AudioCapabilities {
    record: Supported,
    play: Supported,
};

/// How much of what a microphone hears comes at once.
const PIECE: Duration = Duration::from_millis(20);

pub(crate) fn answer(request: AudioRequest) {
    match request {
        // The future of `spawn_blocking` only says when the work ended.
        AudioRequest::Microphones { reply } => drop(spawn_blocking(move || {
            reply.send(microphones());
            Ok(())
        })),
        AudioRequest::Listen { options, reply } => start(move || listen(&options, reply)),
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

fn error(error: Error, permission: Option<Permission>) -> DeviceError {
    match (error.code, permission) {
        (pulse::ACCESS_DENIED, Some(permission)) => DeviceError::PermissionDenied {
            permission,
            can_ask_again: false,
        },
        // No such device, or no server.
        (pulse::NO_ENTITY | pulse::CONNECTION_REFUSED | pulse::CONNECTION_TERMINATED, _) => {
            DeviceError::Unavailable
        }
        (code, _) => DeviceError::Platform {
            code: code.into(),
            message: error.message,
        },
    }
}

fn microphones() -> Result<Vec<MicrophoneInfo>, DeviceError> {
    let pulse = Pulse::get()?;
    let sources = pulse.sources().map_err(|cause| error(cause, None))?;
    Ok(sources
        .into_iter()
        .map(|(id, name)| MicrophoneInfo::new(id, name))
        .collect())
}

fn listen(options: &MicrophoneOptions, reply: DeviceReply<Microphone>) {
    let input = Input::new(options);
    let opened = microphones().and_then(|known| {
        let info = options.choose(known).ok_or(DeviceError::Unavailable)?;
        let format = Format::new(options.sample_rate, options.channels);
        let frames = frames_in(PIECE, options.sample_rate);
        // The server moves a stream without a name when the default changes.
        let device = options.id.as_deref();
        let stream = Pulse::get()?
            .open(Direction::Record, device, format, frames)
            .map_err(|cause| error(cause, Some(Permission::Microphone)))?;
        Ok((info, stream, frames * usize::from(options.channels)))
    });
    let (info, stream, length) = match opened {
        Ok(opened) => opened,
        Err(error) => return reply.send(Err(error)),
    };
    let (handle, switch) = switch();
    reply.send(Ok(Microphone::new(info, input.clone(), handle)));
    let mut samples = vec![0.; length];
    while switch.wish() != Wish::Stop {
        match stream.read(&mut samples) {
            Ok(()) => input.push(&samples),
            Err(cause) => return input.fail(error(cause, None)),
        }
    }
}

fn play(mut source: Source, reply: DeviceReply<Playback>) {
    let format = Format::new(source.sample_rate(), source.channels());
    let latency = source.latency_frames();
    let open = || {
        Pulse::get()?
            .open(Direction::Play, None, format, latency)
            .map_err(|cause| error(cause, None))
    };
    let stream = match open() {
        Ok(stream) => stream,
        Err(error) => return reply.send(Err(error)),
    };
    let (handle, switch) = switch();
    let playback = Playback::new(source.shared().clone(), move |command| {
        handle.set(match command {
            Command::Pause => Wish::Pause,
            Command::Resume => Wish::Run,
        });
    });
    reply.send(Ok(playback));
    let mut samples = vec![0.; (latency / 3).max(1) * usize::from(source.channels())];
    let mut stream = Some(stream);
    if let Err(error) = run(&mut source, &switch, &mut stream, &mut samples, open) {
        source.shared().finish(Err(error));
    }
}

fn run(
    source: &mut Source,
    switch: &Switch,
    stream: &mut Option<Stream>,
    samples: &mut [f32],
    open: impl Fn() -> Result<Stream, DeviceError>,
) -> Result<(), DeviceError> {
    loop {
        if switch.wish() == Wish::Pause {
            // An open stream keeps the sound card awake.
            *stream = None;
        }
        if !switch.wait() {
            return Ok(());
        }
        if stream.is_none() {
            *stream = Some(open()?);
        }
        if !source.fill(samples) {
            return Ok(());
        }
        let Some(stream) = stream else {
            continue;
        };
        // Waits until there is room.
        stream.write(samples).map_err(|cause| error(cause, None))?;
    }
}
