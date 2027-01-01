//! Loading the graphics drivers while the first window is still on its way.
use crate::resources::GpuInstance;
use std::thread::JoinHandle;

/// Loads the system's Vulkan and OpenGL drivers on a worker thread, which is
/// the part of starting the GPU that needs no window. Pass it to
/// [`SharedGpuContext::new_preloaded`](crate::SharedGpuContext::new_preloaded)
/// with the first window; everything that involves its surface stays on the
/// thread that calls that.
///
/// Dropping it waits for the worker: a process must not exit while a driver
/// is still loading.
#[derive(Debug)]
pub struct GpuPreload(Option<JoinHandle<GpuInstance>>);

impl GpuPreload {
    /// Starts loading. Set the environment variables that choose a backend
    /// or a driver before this call.
    #[must_use]
    pub fn start() -> Self {
        // Without a thread the first window loads the drivers itself.
        Self(
            std::thread::Builder::new()
                .name("incular-gpu-preload".into())
                .spawn(|| GpuInstance::new(|_| {}))
                .ok(),
        )
    }

    /// The instance, or `None` when loading it failed.
    pub(crate) fn finish(mut self) -> Option<GpuInstance> {
        self.0.take()?.join().ok()
    }
}

impl Drop for GpuPreload {
    fn drop(&mut self) {
        if let Some(worker) = self.0.take() {
            let _ = worker.join();
        }
    }
}
