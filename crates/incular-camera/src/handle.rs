//! An open camera.

use crate::{
    CameraInfo, Photo,
    output::{DIGITAL_ZOOM, Output, is_mirrored},
};
use incular_platform::device::{DeviceError, DeviceEvents, DeviceFuture, DeviceReply, spawn};
use incular_video::{VideoFrame, VideoTexture, VideoView};
use std::{fmt, ops::RangeInclusive, sync::Arc};

/// What an open camera is told. Its system drops the reply of what it did not
/// offer.
#[derive(Debug)]
#[allow(dead_code, reason = "a webcam takes none of them")]
pub(crate) enum Command {
    Photo(DeviceReply<Photo>),
    Torch(bool, DeviceReply<()>),
    Zoom(f32, DeviceReply<()>),
}

/// What an open camera of the system does. Dropping it turns the camera off.
///
/// A trait and not a closure: one that only uses a number of the guard would
/// not own the guard, and turn the camera off at once.
pub(crate) trait Control: Send + Sync {
    fn run(&self, command: Command);
}

/// An open camera, as its system hands it over.
pub(crate) struct Opened {
    pub(crate) info: CameraInfo,
    pub(crate) has_torch: bool,
    /// The camera takes photos itself, and [`Command::Photo`] works. Otherwise
    /// they are made of frames.
    pub(crate) takes_photos: bool,
    /// The range of [`Command::Zoom`]. Without it the frames are cut.
    pub(crate) zoom: Option<RangeInclusive<f32>>,
    pub(crate) control: Box<dyn Control>,
}

/// An open camera. Clones are the same one, which turns off when the last is
/// dropped.
///
/// Keep it where it lives as long as the page that shows it, such as in a
/// signal or an action's state.
#[derive(Clone)]
pub struct Camera(Arc<Inner>);

struct Inner {
    opened: Opened,
    output: Output,
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.output.close();
    }
}

impl Camera {
    pub(crate) fn new(opened: Opened, output: Output) -> Self {
        Self(Arc::new(Inner { opened, output }))
    }

    #[must_use]
    pub fn info(&self) -> &CameraInfo {
        &self.0.opened.info
    }

    /// A widget with the preview, the right way up and with its aspect ratio.
    /// It is mirrored unless the camera looks away from the user;
    /// [`VideoView::mirrored`] changes that.
    #[must_use]
    pub fn view(&self) -> VideoView {
        VideoView::new(self.texture()).mirrored(is_mirrored(self.info().facing()))
    }

    /// The preview, for a [`VideoView`] of your own.
    #[must_use]
    pub fn texture(&self) -> &VideoTexture {
        self.0.output.texture()
    }

    /// The frames of the preview from now on, always the newest: whoever is
    /// slow misses some. They are not mirrored. See [`VideoFrame::read`] for
    /// their pixels, and let go of each soon, because the camera has only a few
    /// buffers.
    ///
    /// Ends with the camera, with an error if it stopped by itself. It does not
    /// keep the camera open.
    pub fn frames(&self) -> DeviceEvents<VideoFrame> {
        self.0.output.frames()
    }

    /// Takes a photo. It is not mirrored. If the camera is dropped first, this
    /// answers [`DeviceError::Stopped`], unless the photo is already on its way.
    pub fn photo(&self) -> DeviceFuture<Photo> {
        if self.0.opened.takes_photos {
            return self.ask(Command::Photo);
        }
        let mut frames = self.frames();
        spawn(async move {
            let frame = frames.try_next().await?.ok_or(DeviceError::Stopped)?;
            Photo::of_frame(&frame).await
        })
    }

    /// Whether [`Self::set_torch`] works.
    #[must_use]
    pub fn has_torch(&self) -> bool {
        self.0.opened.has_torch
    }

    /// Turns the light beside the camera on or off. Without one the answer is
    /// [`DeviceError::Unsupported`].
    pub fn set_torch(&self, on: bool) -> DeviceFuture<()> {
        if !self.has_torch() {
            return DeviceFuture::ready(Err(DeviceError::Unsupported));
        }
        self.ask(|reply| Command::Torch(on, reply))
    }

    /// The factors that [`Self::set_zoom`] takes, where 1 is the camera's
    /// normal picture. A phone with a wide lens starts below that.
    #[must_use]
    pub fn zoom_range(&self) -> RangeInclusive<f32> {
        self.0.opened.zoom.clone().unwrap_or(DIGITAL_ZOOM)
    }

    /// Zooms the preview, the frames and the photos. A factor outside of
    /// [`Self::zoom_range`] is brought into it.
    pub fn set_zoom(&self, factor: f32) -> DeviceFuture<()> {
        let range = self.zoom_range();
        let factor = if factor.is_nan() { 1. } else { factor };
        let factor = factor.clamp(*range.start(), *range.end());
        if self.0.opened.zoom.is_some() {
            return self.ask(|reply| Command::Zoom(factor, reply));
        }
        self.0.output.set_zoom(factor);
        DeviceFuture::ready(Ok(()))
    }

    /// Answers when the camera stops by itself, with the reason: someone
    /// pulled its plug, or its system failed. It has to be opened again then.
    /// Answers `Ok` when the app lets go of it, which this does not prevent.
    pub fn stopped(&self) -> DeviceFuture<()> {
        self.0.output.stopped()
    }

    fn ask<T>(&self, command: impl FnOnce(DeviceReply<T>) -> Command) -> DeviceFuture<T> {
        let (reply, answer) = DeviceFuture::channel();
        self.0.opened.control.run(command(reply));
        answer
    }
}

impl PartialEq for Camera {
    /// Whether both are the same open camera.
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl fmt::Debug for Camera {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_tuple("Camera").field(self.info()).finish()
    }
}
