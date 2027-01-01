//! Where a system puts the frames of a running capture.

use incular_platform::device::{
    DeviceError, DeviceEventSender, DeviceEvents, DeviceFuture, DeviceReply,
};
use incular_video::{VideoFrame, VideoTexture};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// The frames of one capture, from any thread to whoever wants them.
#[derive(Clone)]
pub(crate) struct Output(Arc<Shared>);

struct Shared {
    texture: VideoTexture,
    state: Mutex<State>,
}

struct State {
    /// A screen on which nothing moves sends no more, so whoever listens later
    /// gets this one first.
    latest: Option<VideoFrame>,
    listeners: Vec<DeviceEventSender<VideoFrame>>,
    /// Wait for the end.
    waiting: Vec<DeviceReply<()>>,
    end: End,
}

enum End {
    NotYet,
    /// The user stopped it, or the app let go of it.
    Closed,
    Failed(DeviceError),
}

impl State {
    fn error(&self) -> Option<DeviceError> {
        match &self.end {
            End::Failed(error) => Some(error.clone()),
            End::NotYet | End::Closed => None,
        }
    }
}

impl Output {
    pub(crate) fn new() -> Self {
        Self(Arc::new(Shared {
            texture: VideoTexture::new(),
            state: Mutex::new(State {
                latest: None,
                listeners: Vec::new(),
                waiting: Vec::new(),
                end: End::NotYet,
            }),
        }))
    }

    pub(crate) fn is_same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    /// Nothing panics under the lock, and no foreign code runs.
    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn texture(&self) -> &VideoTexture {
        &self.0.texture
    }

    /// Whether nobody wants more frames.
    #[allow(dead_code, reason = "some systems tell by themselves")]
    pub(crate) fn has_ended(&self) -> bool {
        !matches!(self.lock().end, End::NotYet)
    }

    /// Shows a new frame and hands it to those who listen.
    pub(crate) fn show(&self, frame: VideoFrame) {
        let (listeners, overtaken) = {
            let mut state = self.lock();
            if !matches!(state.end, End::NotYet) {
                return;
            }
            state.listeners.retain(|listener| !listener.is_abandoned());
            (
                // Whoever comes from now on starts with this frame.
                std::mem::take(&mut state.listeners),
                state.latest.replace(frame.clone()),
            )
        };
        // Not under the lock: it may call into its producer.
        drop(overtaken);
        for listener in &listeners {
            listener.send(frame.clone());
        }
        self.0.texture.show(frame);
        let mut state = self.lock();
        if matches!(state.end, End::NotYet) {
            state.listeners.extend(listeners);
        } else {
            // It ended meanwhile, and nobody else would tell them.
            let error = state.error();
            drop(state);
            self.0.texture.clear();
            end(listeners, error);
        }
    }

    pub(crate) fn frames(&self) -> DeviceEvents<VideoFrame> {
        let mut state = self.lock();
        if let End::Failed(error) = &state.end {
            return DeviceEvents::failed(error.clone());
        }
        let (sender, frames) = DeviceEvents::channel(1);
        if matches!(state.end, End::NotYet) {
            if let Some(latest) = &state.latest {
                sender.send(latest.clone());
            }
            state.listeners.push(sender);
        }
        frames
    }

    /// Answers when the capture ends.
    pub(crate) fn stopped(&self) -> DeviceFuture<()> {
        let mut state = self.lock();
        match &state.end {
            End::NotYet => {
                let (reply, answer) = DeviceFuture::channel();
                state.waiting.retain(|reply| !reply.is_abandoned());
                state.waiting.push(reply);
                answer
            }
            End::Closed => DeviceFuture::ready(Ok(())),
            End::Failed(error) => DeviceFuture::ready(Err(error.clone())),
        }
    }

    /// The capture ended with an error. Only the first end counts.
    pub(crate) fn fail(&self, error: DeviceError) {
        self.finish(End::Failed(error));
    }

    /// The user stopped it, or the app let go of it. Only the first end
    /// counts.
    pub(crate) fn close(&self) {
        self.finish(End::Closed);
    }

    fn finish(&self, how: End) {
        let (listeners, waiting, latest, error) = {
            let mut state = self.lock();
            if !matches!(state.end, End::NotYet) {
                return;
            }
            state.end = how;
            (
                std::mem::take(&mut state.listeners),
                std::mem::take(&mut state.waiting),
                state.latest.take(),
                state.error(),
            )
        };
        // Gives the system its buffers back, whoever still holds the texture.
        drop(latest);
        self.0.texture.clear();
        end(listeners, error.clone());
        for reply in waiting {
            reply.send(error.clone().map_or(Ok(()), Err));
        }
    }
}

fn end(listeners: Vec<DeviceEventSender<VideoFrame>>, error: Option<DeviceError>) {
    for listener in listeners {
        if let Some(error) = &error {
            listener.fail(error.clone());
        }
    }
}
