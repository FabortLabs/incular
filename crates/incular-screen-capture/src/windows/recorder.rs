//! The loop that takes frames from Windows and shows them.

use super::gpu::Gpu;
use crate::{CaptureOptions, output::Output};
use incular_platform::{PhysicalSize, device::DeviceError};
use std::{
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};
use windows::{
    Foundation::TypedEventHandler,
    Graphics::{
        Capture::{
            Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem,
            GraphicsCaptureSession,
        },
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
        SizeInt32,
    },
    Win32::{
        Graphics::{
            Direct3D11::ID3D11Texture2D,
            Dxgi::{DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET},
        },
        System::WinRT::Direct3D11::IDirect3DDxgiInterfaceAccess,
    },
    core::{Interface as _, Result},
};

/// One that waits for its turn, one that Windows draws, and one to spare.
const BUFFERS: i32 = 3;

/// How often to ask whether the GPU was reset while nothing moves.
const LOOK_AFTER: Duration = Duration::from_secs(1);

/// Wakes the thread of a capture.
#[derive(Default)]
pub(super) struct Signal {
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
struct State {
    has_frame: bool,
    is_stopped: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Woken {
    ByFrame,
    ByTime,
    ToStop,
}

impl Signal {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn announce_frame(&self) {
        self.lock().has_frame = true;
        self.changed.notify_one();
    }

    pub(super) fn stop(&self) {
        self.lock().is_stopped = true;
        self.changed.notify_one();
    }

    fn is_stopped(&self) -> bool {
        self.lock().is_stopped
    }

    /// Waits for a frame, the end, or a time.
    fn wait(&self, until: Instant) -> Woken {
        let mut state = self.lock();
        loop {
            if state.is_stopped {
                return Woken::ToStop;
            }
            if std::mem::take(&mut state.has_frame) {
                return Woken::ByFrame;
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Woken::ByTime;
            }
            let waited = self.changed.wait_timeout(state, left);
            state = waited.unwrap_or_else(PoisonError::into_inner).0;
        }
    }
}

/// Tells of frames of `item`, until it is dropped.
struct Session {
    gpu: Gpu,
    device: IDirect3DDevice,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    /// Of the pool's textures.
    size: SizeInt32,
}

impl Drop for Session {
    fn drop(&mut self) {
        // Fails only for what is closed already.
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

impl Session {
    fn new(item: &GraphicsCaptureItem, has_pointer: bool, signal: &Arc<Signal>) -> Result<Self> {
        let gpu = Gpu::new()?;
        let device = gpu.winrt()?;
        let size = item.Size()?;
        // An empty pool is an error, and the first frame tells the size.
        let size = SizeInt32 {
            Width: size.Width.max(1),
            Height: size.Height.max(1),
        };
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &device,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            BUFFERS,
            size,
        )?;
        let arrived = signal.clone();
        pool.FrameArrived(&TypedEventHandler::new(move |_, _| {
            arrived.announce_frame();
            Ok(())
        }))?;
        let session = pool.CreateCaptureSession(item)?;
        if !has_pointer {
            session.SetIsCursorCaptureEnabled(false)?;
        }
        session.StartCapture()?;
        Ok(Self {
            gpu,
            device,
            pool,
            session,
            size,
        })
    }

    /// The newest frame that waits in the pool, if any does.
    fn take(&self) -> Result<Option<Direct3D11CaptureFrame>> {
        let mut newest = None;
        loop {
            match self.pool.TryGetNextFrame() {
                Ok(frame) => release(newest.replace(frame)),
                // No frame is a success without a result.
                Err(error) if error.code().is_ok() => return Ok(newest),
                Err(error) => return Err(error),
            }
        }
    }

    /// Shows `frame`, unless the app has all textures in use.
    fn show(
        &mut self,
        frame: &Direct3D11CaptureFrame,
        output: &Output,
        signal: &Signal,
    ) -> Result<bool> {
        let content = frame.ContentSize()?;
        // A window that is minimized has no picture.
        if content.Width <= 0 || content.Height <= 0 {
            return Ok(true);
        }
        let surface: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
        // SAFETY: the surface is live, and the call checks the interface.
        let picture: ID3D11Texture2D = unsafe { surface.GetInterface()? };
        let copied = self.gpu.copy(&picture, || signal.is_stopped())?;
        let Some(copied) = copied else {
            return Ok(false);
        };
        // In units of 100 nanoseconds.
        let time = u64::try_from(frame.SystemRelativeTime()?.Duration).unwrap_or(0);
        let copied = copied.with_timestamp(Duration::from_nanos(time.saturating_mul(100)));
        // A window that was made smaller fills only a part of it.
        let stored = copied.stored_size();
        let visible = PhysicalSize::new(
            stored.width.min(content.Width.cast_unsigned()),
            stored.height.min(content.Height.cast_unsigned()),
        );
        let copied = copied
            .with_crop(0, 0, visible)
            .expect("the area lies inside the picture");
        output.show(copied);
        Ok(true)
    }

    /// Makes room for all of a window that has changed its size. The next
    /// frame comes at once then.
    fn fit(&mut self, content: SizeInt32) -> Result<()> {
        if content.Width <= 0 || content.Height <= 0 || content == self.size {
            return Ok(());
        }
        self.pool.Recreate(
            &self.device,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            BUFFERS,
            content,
        )?;
        self.size = content;
        Ok(())
    }
}

/// Gives a frame back to its pool.
fn release(frame: Option<Direct3D11CaptureFrame>) {
    if let Some(frame) = frame {
        // Fails only for one that is closed already.
        let _ = frame.Close();
    }
}

pub(super) struct Recorder {
    item: GraphicsCaptureItem,
    session: Session,
    has_pointer: bool,
    interval: Duration,
    output: Output,
    signal: Arc<Signal>,
}

impl Recorder {
    pub(super) fn new(
        item: GraphicsCaptureItem,
        options: &CaptureOptions,
        output: &Output,
        signal: &Arc<Signal>,
    ) -> Result<Self> {
        // The window was closed, or the display unplugged.
        let (closed, ended) = (output.clone(), signal.clone());
        let is_named = options.display.is_some();
        item.Closed(&TypedEventHandler::new(move |_, _| {
            if is_named {
                closed.fail(DeviceError::Unavailable);
            } else {
                closed.close();
            }
            ended.stop();
            Ok(())
        }))?;
        Ok(Self {
            session: Session::new(&item, options.has_pointer, signal)?,
            item,
            has_pointer: options.has_pointer,
            interval: options.interval(),
            output: output.clone(),
            signal: signal.clone(),
        })
    }

    /// Shows frames until the capture ends.
    pub(super) fn record(&mut self) -> Result<()> {
        // Whether this GPU device has shown anything.
        let mut has_worked = false;
        loop {
            let Err(error) = self.record_on_device(&mut has_worked) else {
                return Ok(());
            };
            let is_lost = [DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET];
            if !is_lost.contains(&error.code()) || !std::mem::take(&mut has_worked) {
                return Err(error);
            }
            tracing::warn!("the GPU was reset, and the screen capture starts anew");
            self.session = Session::new(&self.item, self.has_pointer, &self.signal)?;
        }
    }

    fn record_on_device(&mut self, has_worked: &mut bool) -> Result<()> {
        // When the next frame may be shown.
        let mut next = Instant::now();
        // The newest, until its time has come. Windows sends no other after the
        // last of a movement.
        let mut waiting: Option<Direct3D11CaptureFrame> = None;
        loop {
            // With nothing to show, it only looks after the GPU: a lost one may
            // send no more frames.
            let until = match waiting {
                Some(_) => next,
                None => Instant::now() + LOOK_AFTER,
            };
            match self.signal.wait(until) {
                Woken::ToStop => return Ok(()),
                Woken::ByFrame => {
                    if let Some(newest) = self.session.take()? {
                        release(waiting.replace(newest));
                    }
                }
                Woken::ByTime => self.session.gpu.check()?,
            }
            let now = Instant::now();
            if now < next {
                continue;
            }
            let Some(frame) = waiting.take() else {
                continue;
            };
            next = now + self.interval;
            if self.session.show(&frame, &self.output, &self.signal)? {
                *has_worked = true;
                let content = frame.ContentSize()?;
                release(Some(frame));
                self.session.fit(content)?;
            } else {
                // Tries again at `next`.
                waiting = Some(frame);
            }
        }
    }
}
