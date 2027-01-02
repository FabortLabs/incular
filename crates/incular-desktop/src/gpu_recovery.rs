//! Drawing goes on after the GPU device was lost: a driver was updated, reset
//! or crashed, the machine changed its GPU, or a browser took the context
//! away. Windows, application state and focus stay; only the renderers are
//! made again.
use crate::{DesktopHost, PendingWindow, RuntimeWakeEvent};
use incular_core::time::{Duration, Instant};
use incular_platform::WindowOptions;
use incular_wgpu::{SharedGpuContext, SharedImageMaintenance};
use winit::event_loop::ActiveEventLoop;

/// What a platform did to the drawing context of a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GpuContextChange {
    /// It is gone, and nothing can be drawn until it is restored.
    Lost,
    /// It works again, with none of what it held.
    Restored,
}

/// How the desktop host gets from a lost device to the next one.
#[derive(Debug, Default)]
pub(crate) struct GpuRecovery {
    /// The device is gone and some window has no renderer yet.
    pending: bool,
    /// Attempts that failed since drawing last went well.
    failures: u32,
    /// When to try next; `None` while a browser makes the device or keeps
    /// the context.
    retry_at: Option<Instant>,
    lost_at: Option<Instant>,
    /// The lost device was a real GPU, not the CPU.
    hardware: bool,
    /// A first-frame failure chose the alternate backend; do not reject
    /// a usable software adapter on it and repeat the failed route.
    startup_backend_changed: bool,
    /// Windows that opened meanwhile.
    new_windows: Vec<PendingWindow>,
}

impl GpuRecovery {
    /// Attempts a GPU gets to come back before the CPU draws instead, about
    /// three seconds.
    const HARDWARE_ATTEMPTS: u32 = 5;
    /// A device lost again this soon counts as a failed attempt.
    const UNSTABLE: Duration = Duration::from_secs(10);

    /// Without a device to draw on. New windows wait too.
    pub(crate) const fn is_pending(&self) -> bool {
        self.pending
    }

    /// Opens `window` once there is a device.
    pub(crate) fn defer_window(&mut self, window: PendingWindow) {
        self.new_windows.push(window);
    }

    fn begin(&mut self, hardware: bool, now: Instant) {
        let unstable = self
            .lost_at
            .is_some_and(|lost_at| now.saturating_duration_since(lost_at) < Self::UNSTABLE);
        self.failures = if unstable { self.failures + 1 } else { 0 };
        self.pending = true;
        self.lost_at = Some(now);
        self.hardware = hardware;
        self.retry_at = Some(if unstable { now + self.delay() } else { now });
    }

    fn note_failure(&mut self, now: Instant) {
        self.failures = self.failures.saturating_add(1);
        self.retry_at = Some(now + self.delay());
    }

    /// A driver reset is over within a fraction of a second, an update may
    /// take minutes.
    fn delay(&self) -> Duration {
        Duration::from_millis(50 << self.failures.min(6))
    }
}

impl DesktopHost {
    /// Notices a lost device and replaces it. Runs on every pass of the event
    /// loop; without a loss it costs one query of the device. Returns when to
    /// be called again if there is no device yet.
    pub(crate) fn recover_lost_gpu(&mut self, target: &ActiveEventLoop) -> Option<Instant> {
        let change = self.platform_services.take_gpu_context_change();
        // Only the last change is known, and a restored context was lost.
        if change.is_some() || self.is_gpu_lost() {
            self.give_up_gpu();
        }
        match change {
            Some(GpuContextChange::Lost) => self.gpu_recovery.retry_at = None,
            Some(GpuContextChange::Restored) if self.gpu_recovery.pending => {
                self.gpu_recovery.retry_at = Some(Instant::now());
            }
            _ => {}
        }
        let now = Instant::now();
        if self.gpu_recovery.retry_at.is_some_and(|at| at <= now) {
            self.replace_renderers(target);
        }
        self.gpu_recovery.retry_at
    }

    /// Drops everything that belongs to the lost device. Direct3D 12 makes no
    /// new device for an adapter while anything holds on to a removed one.
    pub(crate) fn give_up_gpu(&mut self) {
        let Some(shared) = self.shared_gpu.take() else {
            return;
        };
        incular_core::FlutterError::report_unhandled(
            "incular-desktop",
            "Incular lost the GPU device and makes a new one",
        );
        self.gpu_recovery.startup_backend_changed = shared.recover_startup_loss();
        self.gpu_recovery
            .begin(!shared.is_software(), Instant::now());
        // Popup windows come back with their owner's next frame.
        let popups: Vec<_> = self.transient_native_ids.keys().copied().collect();
        for popup in popups {
            self.transient_context().destroy_transient_host(popup);
        }
        for state in self.windows.values_mut() {
            state.frame_pacer.reset();
            state.surface.detach();
            state.scene_beside_popups = incular_rendering::DisplayList::default();
            #[cfg(feature = "devtools")]
            state.pending_frames.clear();
        }
        self.shared_image_maintenance = SharedImageMaintenance::new();
        // Asks the sources of external textures to let go of the device too.
        drop(shared);
    }

    /// Makes renderers for the windows that have none.
    fn replace_renderers(&mut self, target: &ActiveEventLoop) {
        self.gpu_recovery.retry_at = None;
        let mut waiting: Vec<_> = self
            .windows
            .values()
            .filter(|state| !state.surface.is_attached())
            .map(|state| PendingWindow {
                id: state.surface.id(),
                options: WindowOptions {
                    transparency_mode: state.transparency_mode,
                    background_color: state.background_color,
                    ..WindowOptions::default()
                },
                window: state.window.clone(),
                metrics: state.surface.metrics(),
            })
            .collect();
        waiting.append(&mut self.gpu_recovery.new_windows);
        let mut waiting = waiting.into_iter();
        for window in waiting.by_ref() {
            self.start_renderer(target, window);
            if self.shared_gpu.is_none() {
                // The first one failed or, in a browser, comes later. The
                // others wait for its device.
                break;
            }
        }
        let new = waiting.filter(|window| !self.native_ids.contains_key(&window.id));
        self.gpu_recovery.new_windows.extend(new);
        if self.shared_gpu.is_some() {
            self.gpu_recovery.pending = false;
        }
    }

    /// Takes the renderer made for a window, or arranges another attempt.
    /// Returns what is left to do for a window that is not open yet.
    pub(crate) fn take_renderer(
        &mut self,
        target: &ActiveEventLoop,
        window: PendingWindow,
        renderer: crate::NewRenderer,
    ) -> Option<(PendingWindow, crate::NewRenderer)> {
        let existing = self.native_ids.get(&window.id).copied();
        let lost = match &renderer {
            Ok((_, shared)) => shared.gpu().is_lost(),
            // With a device that works, the problem is this window's own.
            Err(_) => {
                self.is_gpu_lost() || (self.gpu_recovery.pending && self.shared_gpu.is_none())
            }
        };
        let too_slow = self.gpu_recovery.pending
            && !self.gpu_recovery.startup_backend_changed
            && self.gpu_recovery.hardware
            && self.gpu_recovery.failures < GpuRecovery::HARDWARE_ATTEMPTS
            && matches!(&renderer, Ok((_, shared)) if shared.is_software());
        if lost || too_slow {
            let problem = match &renderer {
                Ok(_) if too_slow => "only the CPU could draw so far".to_owned(),
                Ok(_) => "the new device was lost as well".to_owned(),
                Err(error) => error.to_string(),
            };
            // A just-created renderer can lose the device before it is
            // installed as shared_gpu. Advance the startup decision before
            // dropping that context too.
            if lost && let Ok((_, shared)) = &renderer {
                self.gpu_recovery.startup_backend_changed |= shared.recover_startup_loss();
            }
            // Before the attempt that follows, for the reason above.
            drop(renderer);
            self.give_up_gpu();
            if self.gpu_recovery.failures == 0 {
                incular_core::FlutterError::report_unhandled(
                    "incular-desktop",
                    format!("Incular has no new GPU device yet: {problem}"),
                );
            }
            self.gpu_recovery.pending = true;
            self.gpu_recovery.note_failure(Instant::now());
            if existing.is_none() {
                self.gpu_recovery.defer_window(window);
            }
            return None;
        }
        let Some(state) = existing.and_then(|native_id| self.windows.get_mut(&native_id)) else {
            return Some((window, renderer));
        };
        if state.surface.is_attached() {
            return None;
        }
        let (renderer, shared) = match renderer {
            Ok(renderer) => renderer,
            Err(error) => {
                // A device without this window's kind of surface.
                incular_core::FlutterError::report_unhandled(
                    "incular-desktop",
                    format!("Incular renderer initialization failed: {error}"),
                );
                let _ = self.application.close_window(window.id);
                return None;
            }
        };
        state.surface.attach(renderer);
        // It may have been resized while a browser made the renderer.
        let size = state.surface.metrics().physical_size;
        if state.surface.renderer().physical_size() != size {
            state.surface.renderer().resize(size);
        }
        state.window.request_redraw();
        if self.shared_gpu.is_none() {
            self.share_gpu(shared);
            if cfg!(target_arch = "wasm32") {
                // The others waited for this device.
                self.replace_renderers(target);
            }
        }
        None
    }

    /// Keeps the device for every window to come, and wakes the event loop
    /// when it is lost: nothing else would while no window draws.
    pub(crate) fn share_gpu(&mut self, shared: SharedGpuContext) {
        let proxy = self.event_proxy.clone();
        shared.gpu().on_lost(move || {
            let _ = proxy.send_event(RuntimeWakeEvent::Runtime);
        });
        self.shared_gpu = Some(shared);
    }

    pub(crate) fn is_gpu_lost(&self) -> bool {
        self.shared_gpu
            .as_ref()
            .is_some_and(|shared| shared.gpu().is_lost())
    }
}
