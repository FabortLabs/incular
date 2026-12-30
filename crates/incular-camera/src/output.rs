//! Where a system puts the frames of an open camera.

use crate::options::Facing;
use incular_platform::{
    PhysicalSize,
    device::{DeviceError, DeviceEventSender, DeviceEvents, DeviceFuture, DeviceReply},
};
use incular_video::{VideoFrame, VideoTexture};
use std::{
    ops::RangeInclusive,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

/// What a camera without a zoom of its own does by cutting its frames.
pub(crate) const DIGITAL_ZOOM: RangeInclusive<f32> = 1.0..=4.0;

/// The frames of one camera, from any thread to whoever wants them.
#[derive(Clone)]
pub(crate) struct Output(Arc<Shared>);

struct Shared {
    texture: VideoTexture,
    state: Mutex<State>,
}

struct State {
    /// How far to cut the frames; 1 leaves them whole.
    zoom: f32,
    listeners: Vec<DeviceEventSender<VideoFrame>>,
    /// Wait for the end.
    waiting: Vec<DeviceReply<()>>,
    end: End,
}

enum End {
    NotYet,
    Closed,
    Failed(DeviceError),
}

impl Output {
    pub(crate) fn new() -> Self {
        Self(Arc::new(Shared {
            texture: VideoTexture::new(),
            state: Mutex::new(State {
                zoom: 1.,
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

    pub(crate) fn set_zoom(&self, zoom: f32) {
        self.lock().zoom = zoom;
    }

    /// The part of a picture of `size` that the digital zoom leaves.
    pub(crate) fn zoomed(&self, size: PhysicalSize) -> (u32, u32, PhysicalSize) {
        zoomed(size, self.lock().zoom)
    }

    /// Shows a new frame and hands it to those who listen.
    pub(crate) fn show(&self, frame: VideoFrame) {
        let listeners = {
            let mut state = self.lock();
            if !matches!(state.end, End::NotYet) {
                return;
            }
            state.listeners.retain(|listener| !listener.is_abandoned());
            std::mem::take(&mut state.listeners)
        };
        let (x, y, size) = self.zoomed(frame.stored_size());
        let frame = frame
            .with_crop(x, y, size)
            .expect("the zoom stays inside the picture");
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
        state.listeners.push(sender);
        frames
    }

    /// Answers when the camera ends by itself.
    pub(crate) fn stopped(&self) -> DeviceFuture<()> {
        let mut state = self.lock();
        if let End::Failed(error) = &state.end {
            return DeviceFuture::ready(Err(error.clone()));
        }
        let (reply, answer) = DeviceFuture::channel();
        state.waiting.retain(|reply| !reply.is_abandoned());
        state.waiting.push(reply);
        answer
    }

    /// The camera ended by itself. Only the first call counts.
    pub(crate) fn fail(&self, error: DeviceError) {
        self.finish(End::Failed(error));
    }

    /// The app let go of the camera.
    pub(crate) fn close(&self) {
        self.finish(End::Closed);
    }

    /// Whether the app has let go of the camera.
    #[cfg(target_os = "ios")]
    pub(crate) fn is_closed(&self) -> bool {
        matches!(self.lock().end, End::Closed)
    }

    fn finish(&self, how: End) {
        let (listeners, waiting, error) = {
            let mut state = self.lock();
            if !matches!(state.end, End::NotYet) {
                return;
            }
            state.end = how;
            (
                std::mem::take(&mut state.listeners),
                std::mem::take(&mut state.waiting),
                state.error(),
            )
        };
        // Gives the camera its buffers back, whoever still holds the texture.
        self.0.texture.clear();
        end(listeners, error.clone());
        for reply in waiting {
            reply.send(error.clone().map_or(Ok(()), Err));
        }
    }
}

impl State {
    fn error(&self) -> Option<DeviceError> {
        match &self.end {
            End::Failed(error) => Some(error.clone()),
            End::NotYet | End::Closed => None,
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

/// The middle of a picture, on even pixels as YUV wants it.
pub(crate) fn zoomed(size: PhysicalSize, zoom: f32) -> (u32, u32, PhysicalSize) {
    if zoom <= 1. {
        return (0, 0, size);
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        clippy::cast_sign_loss,
        reason = "sizes of pictures, made smaller"
    )]
    let cut = |length: u32| {
        let kept = ((length as f32 / zoom) as u32).max(2) & !1;
        let kept = kept.min(length);
        (((length - kept) / 2) & !1, kept)
    };
    let ((x, width), (y, height)) = (cut(size.width), cut(size.height));
    (x, y, PhysicalSize::new(width, height))
}

/// People expect to see themselves as in a mirror, and only a camera that
/// looks the other way is sure not to show them.
pub(crate) const fn is_mirrored(facing: Option<Facing>) -> bool {
    !matches!(facing, Some(Facing::Back))
}
