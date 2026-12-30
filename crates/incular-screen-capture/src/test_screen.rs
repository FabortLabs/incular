//! A screen without a device.

use crate::{
    CaptureOptions, DisplayInfo, ScreenCapture, ScreenCaptureRequest, fake, output::Output,
};
use incular_platform::device::{DeviceError, FakeHost};
use incular_video::VideoFrame;
use std::{
    fmt,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

/// The only screen there is until it is dropped, for tests. The app captures
/// it without a dialog, and gets the frames that the test shows.
///
/// ```
/// use incular_screen_capture::{self as screen_capture, TestScreen};
/// use incular_video::{PhysicalSize, RgbLayout, VideoFrame};
///
/// # async fn test() -> Result<(), incular_platform::device::DeviceError> {
/// let test = TestScreen::new();
/// let capture = screen_capture::start().await?.expect("no dialog to close");
/// let red = VideoFrame::from_rgb(RgbLayout::Rgba, PhysicalSize::new(1, 1), [255, 0, 0, 255]);
/// test.show(red.expect("four bytes"));
/// assert!(capture.texture().latest().is_some());
///
/// drop(capture);
/// assert!(!test.is_captured());
/// # Ok(())
/// # }
/// ```
///
/// A frame that is shown before the app starts is its first one, which is what
/// a screenshot takes. Use [`fake`] for a user who closes the dialog.
pub struct TestScreen {
    state: Arc<Mutex<State>>,
    _host: FakeHost,
}

#[derive(Default)]
struct State {
    /// What is on the screen.
    frame: Option<VideoFrame>,
    capture: Option<(Output, CaptureOptions)>,
}

type Shared = Arc<Mutex<State>>;

fn lock(state: &Shared) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Ends the capture when it is dropped.
struct Running {
    state: Shared,
    output: Output,
}

impl Drop for Running {
    fn drop(&mut self) {
        let mut state = lock(&self.state);
        // After its end the app may have started another.
        if matches!(&state.capture, Some((output, _)) if output.is_same(&self.output)) {
            state.capture = None;
        }
    }
}

impl TestScreen {
    #[must_use]
    pub fn new() -> Self {
        Self::with_displays([])
    }

    /// One whose [`displays`](crate::displays) are these.
    #[must_use]
    pub fn with_displays(displays: impl IntoIterator<Item = DisplayInfo>) -> Self {
        let displays: Vec<_> = displays.into_iter().collect();
        let state = Shared::default();
        let shared = state.clone();
        let host = fake(move |request| match request {
            ScreenCaptureRequest::Displays { reply } => reply.send(Ok(displays.clone())),
            ScreenCaptureRequest::Start { options, reply } => {
                let is_there = |id: &String| displays.iter().any(|display| display.id() == id);
                reply.send(if options.display.as_ref().is_none_or(is_there) {
                    start(&shared, options).map(Some)
                } else {
                    Err(DeviceError::Unavailable)
                });
            }
        });
        Self { state, _host: host }
    }

    /// Whether the app captures it.
    #[must_use]
    pub fn is_captured(&self) -> bool {
        lock(&self.state).capture.is_some()
    }

    /// What the app asked for, while it captures.
    #[must_use]
    pub fn options(&self) -> Option<CaptureOptions> {
        let state = lock(&self.state);
        state.capture.as_ref().map(|(_, options)| options.clone())
    }

    /// Changes what is on the screen.
    pub fn show(&self, frame: VideoFrame) {
        let (output, _old) = {
            let mut state = lock(&self.state);
            let old = state.frame.replace(frame.clone());
            (
                state.capture.as_ref().map(|(output, _)| output.clone()),
                old,
            )
        };
        if let Some(output) = output {
            output.show(frame);
        }
    }

    /// Ends the capture as the user does, in the system's controls.
    pub fn stop(&self) {
        if let Some(output) = self.take() {
            output.close();
        }
    }

    /// Ends the capture with `error`.
    pub fn fail(&self, error: DeviceError) {
        if let Some(output) = self.take() {
            output.fail(error);
        }
    }

    fn take(&self) -> Option<Output> {
        lock(&self.state).capture.take().map(|(output, _)| output)
    }
}

fn start(state: &Shared, options: CaptureOptions) -> Result<ScreenCapture, DeviceError> {
    let output = Output::new();
    let frame = {
        let mut state = lock(state);
        if state.capture.is_some() {
            return Err(DeviceError::Busy);
        }
        state.capture = Some((output.clone(), options));
        state.frame.clone()
    };
    if let Some(frame) = frame {
        output.show(frame);
    }
    let running = Running {
        state: state.clone(),
        output: output.clone(),
    };
    Ok(ScreenCapture::new(output, running))
}

impl Default for TestScreen {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for TestScreen {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("TestScreen")
            .field("is_captured", &self.is_captured())
            .finish()
    }
}
