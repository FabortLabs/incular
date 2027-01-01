//! Audio Queue Services, for iPhones, iPads and Macs. A queue has threads of
//! its own, converts rates and channels, and follows the user to other
//! speakers.

mod queue;
#[cfg_attr(target_os = "ios", path = "ios.rs")]
#[cfg_attr(target_os = "macos", path = "macos.rs")]
mod session;

use crate::{
    AudioCapabilities, AudioRequest, Microphone, MicrophoneOptions, Playback, Source,
    microphone::Input, playback::Command, samples::frames_in,
};
use incular_platform::{
    CapabilitySupport::Supported,
    device::{DeviceError, spawn, spawn_blocking},
    permissions::{self, Permission},
};
use queue::Queue;
use std::{sync::Arc, time::Duration};

pub(crate) const CAPABILITIES: AudioCapabilities = AudioCapabilities {
    record: Supported,
    play: Supported,
};

/// How much of what a microphone hears comes at once.
const PIECE: Duration = Duration::from_millis(20);

pub(crate) fn answer(request: AudioRequest) {
    // The futures of both only say when the work ended.
    match request {
        AudioRequest::Microphones { reply } => drop(spawn_blocking(move || {
            reply.send(session::microphones());
            Ok(())
        })),
        AudioRequest::Listen { options, reply } => drop(spawn(async move {
            let allowed = permissions::request(Permission::Microphone).await;
            match allowed.and_then(|status| status.require(Permission::Microphone)) {
                Ok(()) => drop(spawn_blocking(move || {
                    reply.send(listen(&options));
                    Ok(())
                })),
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

/// Stops the queue in the background, because that waits for its threads.
struct Open {
    queue: Option<Arc<Queue>>,
    _watch: session::Watch,
    /// Of a microphone.
    session: Option<session::Recording>,
}

impl Drop for Open {
    fn drop(&mut self) {
        let (queue, session) = (self.queue.take(), self.session.take());
        drop(spawn_blocking(move || {
            // In this order: the queue needs the session until then.
            drop((queue, session));
            Ok(())
        }));
    }
}

fn listen(options: &MicrophoneOptions) -> Result<Microphone, DeviceError> {
    let (info, session) = session::start_recording(options)?;
    let input = Input::new(options);
    let heard = input.clone();
    let failed = input.clone();
    let queue = Queue::record(
        options.sample_rate,
        options.channels,
        frames_in(PIECE, options.sample_rate),
        move |samples| heard.push(samples),
        move |error| failed.fail(error),
    )?;
    #[cfg(target_os = "macos")]
    queue.set_device(info.id())?;
    queue.start()?;
    let queue = Arc::new(queue);
    let open = Open {
        _watch: session::Watch::microphone(&queue, &info, options),
        queue: Some(queue),
        session: Some(session),
    };
    Ok(Microphone::new(info, input, open))
}

fn play(mut source: Source) -> Result<Playback, DeviceError> {
    let shared = source.shared().clone();
    let failed = shared.clone();
    let queue = Queue::play(
        source.sample_rate(),
        source.channels(),
        // Three buffers are on the way.
        (source.latency_frames() / 3).max(1),
        move |samples| source.fill(samples),
        move |error| failed.finish(Err(error)),
    )?;
    queue.start()?;
    let queue = Arc::new(queue);
    let open = Open {
        _watch: session::Watch::sound(&queue),
        queue: Some(queue),
        session: None,
    };
    Ok(Playback::new(shared, move |command| {
        if let Some(queue) = &open.queue {
            queue.set_paused(command == Command::Pause);
        }
    }))
}
