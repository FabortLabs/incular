//! A running capture.

use crate::output::Output;
use incular_platform::device::{DeviceEvents, DeviceFuture};
use incular_video::{VideoFrame, VideoTexture, VideoView};
use std::{any::Any, fmt, sync::Arc};

/// A running capture of a screen, a window or an app. Clones are the same one,
/// which ends when the last is dropped.
///
/// Keep it where it lives as long as it should run, such as in a signal or an
/// action's state.
#[derive(Clone)]
pub struct ScreenCapture(Arc<Inner>);

struct Inner {
    output: Output,
    /// Dropping it ends the capture.
    _source: Box<dyn Any + Send + Sync>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.output.close();
    }
}

impl ScreenCapture {
    /// `source` ends the capture when it is dropped, on any thread.
    pub(crate) fn new(output: Output, source: impl Send + Sync + 'static) -> Self {
        Self(Arc::new(Inner {
            output,
            _source: Box::new(source),
        }))
    }

    /// A widget that shows what is captured, with its aspect ratio.
    #[must_use]
    pub fn view(&self) -> VideoView {
        VideoView::new(self.texture())
    }

    /// The picture for a [`VideoView`] of your own.
    #[must_use]
    pub fn texture(&self) -> &VideoTexture {
        self.0.output.texture()
    }

    /// The frames, from the one on screen now: always the newest, so whoever is
    /// slow misses some. Their size changes with the window or the turn of the
    /// phone. See [`VideoFrame::read`] for their pixels, and let go of each
    /// soon, because the system has only a few buffers.
    ///
    /// In a browser a frame is not a picture of its own, but what is captured
    /// when it is drawn or read. Read it at once to compare it with a later one.
    /// While the user looks at another tab, a browser may send one frame a
    /// second.
    ///
    /// Ends with the capture, with an error if it failed. It does not keep the
    /// capture running.
    pub fn frames(&self) -> DeviceEvents<VideoFrame> {
        self.0.output.frames()
    }

    /// Answers when the capture has ended. `Ok` means that the user stopped it
    /// in the system's own controls, that what the user chose is gone, such as a
    /// window that was closed, or that the app let go of it, which this does
    /// not prevent. A display that the app named, or that was captured without
    /// asking, answers
    /// [`Unavailable`](incular_platform::device::DeviceError::Unavailable) when
    /// it is unplugged.
    pub fn stopped(&self) -> DeviceFuture<()> {
        self.0.output.stopped()
    }
}

impl PartialEq for ScreenCapture {
    /// Whether both are the same capture.
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl fmt::Debug for ScreenCapture {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("ScreenCapture")
    }
}
