//! A camera without a device.

use crate::{
    Camera, CameraInfo, CameraRequest, fake,
    handle::{Command, Control, Opened},
    output::Output,
};
use incular_platform::device::{DeviceError, FakeHost};
use incular_video::VideoFrame;
use std::{
    fmt,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

/// The only camera there is until it is dropped, for tests. The app opens it
/// without a prompt, and gets the frames that the test shows.
///
/// ```
/// use incular_camera::{self as camera, TestCamera};
/// use incular_video::{PhysicalSize, RgbLayout, VideoFrame};
///
/// # async fn test() -> Result<(), incular_platform::device::DeviceError> {
/// let test = TestCamera::new();
/// let camera = camera::open().await?;
/// let red = VideoFrame::from_rgb(RgbLayout::Rgba, PhysicalSize::new(1, 1), [255, 0, 0, 255]);
/// test.show(red.expect("four bytes"));
/// assert!(camera.texture().latest().is_some());
///
/// drop(camera);
/// assert!(!test.is_open());
/// # Ok(())
/// # }
/// ```
///
/// Photos are made of the next frame. Use [`fake`] for a device that has no
/// camera, or a user who refuses.
pub struct TestCamera {
    state: Arc<Mutex<State>>,
    _host: FakeHost,
}

#[derive(Default)]
struct State {
    output: Option<Output>,
    is_torch_on: bool,
}

type Shared = Arc<Mutex<State>>;

fn lock(state: &Shared) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Turns the camera off when it is dropped.
struct Open {
    state: Shared,
    output: Output,
}

impl Drop for Open {
    fn drop(&mut self) {
        let mut state = lock(&self.state);
        // After a failure the app may have opened it anew.
        if matches!(&state.output, Some(output) if output.is_same(&self.output)) {
            *state = State::default();
        }
    }
}

impl Control for Open {
    fn run(&self, command: Command) {
        if let Command::Torch(on, reply) = command {
            lock(&self.state).is_torch_on = on;
            reply.send(Ok(()));
        }
    }
}

impl TestCamera {
    #[must_use]
    pub fn new() -> Self {
        Self::with_info(CameraInfo::new("test", "Test camera"))
    }

    /// One that says this of itself.
    #[must_use]
    pub fn with_info(info: CameraInfo) -> Self {
        let state = Shared::default();
        let shared = state.clone();
        let host = fake(move |request| match request {
            CameraRequest::List { reply } => reply.send(Ok(vec![info.clone()])),
            CameraRequest::Open { options, reply } => {
                reply.send(match options.choose(vec![info.clone()]) {
                    Some(info) => open(&shared, info),
                    None => Err(DeviceError::Unavailable),
                });
            }
        });
        Self { state, _host: host }
    }

    /// Whether the app has the camera open.
    #[must_use]
    pub fn is_open(&self) -> bool {
        lock(&self.state).output.is_some()
    }

    #[must_use]
    pub fn is_torch_on(&self) -> bool {
        lock(&self.state).is_torch_on
    }

    /// Takes a frame. Does nothing while the camera is closed.
    pub fn show(&self, frame: VideoFrame) {
        let output = lock(&self.state).output.clone();
        if let Some(output) = output {
            output.show(frame);
        }
    }

    /// Stops the camera with `error`, as when someone pulls its plug.
    pub fn fail(&self, error: DeviceError) {
        let output = std::mem::take(&mut *lock(&self.state)).output;
        if let Some(output) = output {
            output.fail(error);
        }
    }
}

fn open(state: &Shared, info: CameraInfo) -> Result<Camera, DeviceError> {
    let output = Output::new();
    {
        let mut state = lock(state);
        if state.output.is_some() {
            return Err(DeviceError::Busy);
        }
        state.output = Some(output.clone());
    }
    let open = Open {
        state: state.clone(),
        output: output.clone(),
    };
    let opened = Opened {
        info,
        has_torch: true,
        takes_photos: false,
        zoom: None,
        control: Box::new(open),
    };
    Ok(Camera::new(opened, output))
}

impl Default for TestCamera {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for TestCamera {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("TestCamera")
            .field("is_open", &self.is_open())
            .finish()
    }
}
