//! The shared host's diagnostic state on mobile. Only an explicit debug
//! launch allocates a state, a transport or a deferred tree-sample timer.

use incular_core::time::Instant;
use incular_host::{
    HostSurface,
    devtools::runner::{DevToolsState, RendererMemory},
};
use incular_runtime::{Application, RuntimeWake};
use incular_wgpu::SharedGpuContext;
use std::{
    io,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

pub(crate) struct MobileDevTools {
    pub state: DevToolsState,
    deferred: super::DelayedFrameWake,
    logs_alive: Arc<AtomicBool>,
}

impl MobileDevTools {
    pub fn start(
        root: &Path,
        application: &Application,
        wake: Arc<dyn RuntimeWake>,
    ) -> io::Result<Option<Box<Self>>> {
        let agent = incular_devtools::mobile::spawn(root, || application.tokio_handle(), {
            let wake = wake.clone();
            Arc::new(move || wake.wake())
        })?;
        let Some(agent) = agent else {
            return Ok(None);
        };
        let logs_alive = Arc::new(AtomicBool::new(true));
        incular_runtime::set_log_wake({
            let alive = logs_alive.clone();
            let wake = Arc::downgrade(&wake);
            Arc::new(move || {
                if alive.load(Ordering::Acquire)
                    && let Some(wake) = wake.upgrade()
                {
                    wake.wake();
                }
            })
        });
        Ok(Some(Box::new(Self {
            state: DevToolsState::new(Some(agent)),
            deferred: super::DelayedFrameWake::new(wake),
            logs_alive,
        })))
    }

    /// Drains bounded commands on the real mobile event loop, never on Tokio.
    pub fn drain(
        &mut self,
        application: &mut Application,
        shared: Option<&SharedGpuContext>,
        surface: Option<&HostSurface>,
    ) -> bool {
        let _ = self.state.drain(application, &|| {
            RendererMemory::of_surfaces(shared, surface.into_iter())
        });
        self.flush_tree(application);
        self.state.agent_stopped()
    }

    /// A single cancellable wake publishes the last throttled tree even
    /// when the view goes idle. No frame or periodic poll needs to be drawn.
    pub fn flush_tree(&mut self, application: &Application) {
        let at = self
            .state
            .flush_deferred_tree_updates(application, Instant::now());
        self.deferred.sync(at, || application.tokio_handle());
    }
}

impl Drop for MobileDevTools {
    fn drop(&mut self) {
        self.logs_alive.store(false, Ordering::Release);
    }
}
