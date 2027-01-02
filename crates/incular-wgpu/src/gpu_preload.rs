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
pub struct GpuPreload {
    worker: Option<JoinHandle<GpuInstance>>,
    selected: Option<wgpu::Backends>,
}

impl GpuPreload {
    /// Starts loading. Set the environment variables that choose a backend
    /// or a driver before this call.
    #[must_use]
    pub fn start() -> Self {
        // Explicit backend names are validated by SharedGpuContext::new;
        // do not load an unsupported override on the worker first.
        if !crate::backend_policy::automatic() {
            return Self {
                worker: None,
                selected: None,
            };
        }
        let selected = crate::backend_policy::current();
        let worker = std::thread::Builder::new()
            .name("incular-gpu-preload".into())
            .spawn(move || {
                let startup = selected.map(crate::backend_policy::StartupState::new);
                let _journal = startup
                    .as_ref()
                    .and_then(crate::backend_policy::StartupState::guard);
                GpuInstance::new(|descriptor| {
                    if let Some(backend) = selected {
                        descriptor.backends = backend;
                    }
                })
            })
            .ok();
        Self { worker, selected }
    }

    /// None means no worker could be started. A failed running worker is a
    /// failed attempt, not an instruction to reload the same native driver.
    pub(crate) fn finish(mut self) -> Option<(Result<GpuInstance, ()>, Option<wgpu::Backends>)> {
        Some((self.worker.take()?.join().map_err(|_| ()), self.selected))
    }
}

impl Drop for GpuPreload {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
