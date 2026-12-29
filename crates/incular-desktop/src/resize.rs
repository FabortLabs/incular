//! Win32 can composite the new client rectangle as soon as WM_SIZE returns.
//! Share one deadline across older frames, the new frame and DWM. Never pump
//! native events or run the application's command queue while waiting.

#[cfg(not(target_arch = "wasm32"))]
use super::IncularWindowEvent;
use super::{ActiveEventLoop, DesktopHost, IncularWindowId, NativeWindowId, PhysicalSize};
use incular_core::time::{Duration, Instant};
use incular_platform::NativeWindowSystem;

pub(super) fn resize_deadline(
    system: Option<NativeWindowSystem>,
    previous: PhysicalSize,
    size: PhysicalSize,
    visible: bool,
    occluded: bool,
    can_present: impl FnOnce() -> bool,
    minimized: impl FnOnce() -> bool,
) -> Option<Instant> {
    (system == Some(NativeWindowSystem::Win32)
        && previous != size
        && !size.is_zero()
        && visible
        && !occluded
        && can_present()
        && !minimized())
    .then(|| Instant::now() + Duration::from_millis(100))
}

impl DesktopHost {
    /// Only Winit's top-level size notifications may start a frame. A
    /// synchronous acknowledgment of request_inner_size during app work
    /// always takes the ordinary deferred redraw path in resize_window.
    pub(super) fn native_resize(
        &mut self,
        target: &ActiveEventLoop,
        native_id: NativeWindowId,
        id: IncularWindowId,
        size: PhysicalSize,
        scale: f64,
    ) {
        #[cfg(target_arch = "wasm32")]
        let _ = (target, native_id);
        #[cfg(not(target_arch = "wasm32"))]
        {
            let state = &self.windows[&native_id];
            let deadline = resize_deadline(
                self.window_system,
                state.surface.metrics().physical_size,
                size,
                state.presentation_visible && state.reveal_deadline.is_none() && !self.suspended,
                state.environment.is_occluded(),
                || {
                    state.surface.is_attached()
                        && !self.is_gpu_lost()
                        && !self.application.window_awaits_resize(id)
                },
                || state.window.is_minimized().unwrap_or(false),
            );
            if let Some(deadline) = deadline {
                if !self.update_metrics(id, native_id, size, scale) {
                    return;
                }
                // An older present cannot satisfy this resize. Leave a
                // timed-out pipeline to the regular event-loop wake.
                if self.finish_presentations(native_id, deadline).is_none()
                    || self.is_gpu_lost()
                    || Instant::now() >= deadline
                {
                    self.windows[&native_id].window.request_redraw();
                    return;
                }
                let t0 = Instant::now();
                for (switch, ms) in [('s', 4), ('S', 8)] {
                    // A busy loop: sleeping is far coarser than this.
                    while rz(switch) && t0.elapsed() < Duration::from_millis(ms) {}
                }
                self.route_window_event(native_id, IncularWindowEvent::redraw_requested(id));
                let presented = self.redraw_window(target, id)
                    || self.finish_presentations(native_id, deadline) == Some(true);
                let t1 = Instant::now();
                if presented && !rz('f') {
                    self.platform_services.flush_resize(deadline);
                }
                if rz('t') {
                    eprintln!(
                        "RZ {}x{} before {:?} frame {:?} flush {:?} ok {presented}",
                        size.width,
                        size.height,
                        t0 - (deadline - Duration::from_millis(100)),
                        t1 - t0,
                        t1.elapsed()
                    );
                }
                return;
            }
        }
        self.resize_window(id, size, scale);
    }

    /// Win32 reports the move of a window that also changed size first, while
    /// the new size is already on the screen. Draw that size before doing the
    /// bookkeeping of the move, which asks the system for every display.
    pub(super) fn resize_before_move(
        &mut self,
        target: &ActiveEventLoop,
        native_id: NativeWindowId,
        id: IncularWindowId,
    ) {
        if self.window_system != Some(NativeWindowSystem::Win32) {
            return;
        }
        let state = &self.windows[&native_id];
        let metrics = state.surface.metrics();
        let size = state.window.inner_size();
        let size = PhysicalSize::new(size.width, size.height);
        if size != metrics.physical_size && !size.is_zero() {
            self.native_resize(target, native_id, id, size, metrics.scale_factor);
        }
    }

    /// Some(true) means this window's last queued UI frame was presented.
    /// Other windows' completions still go through ordinary settlement.
    #[cfg(not(target_arch = "wasm32"))]
    fn finish_presentations(
        &mut self,
        native_id: NativeWindowId,
        deadline: Instant,
    ) -> Option<bool> {
        let mut presented = false;
        while let Some(state) = self.windows.get(&native_id)
            && state.surface.frames_in_flight() != 0
        {
            let completion = self.compositor.as_mut()?.wait_for_completion(deadline)?;
            let ours = state.surface.awaits(&completion) && !completion.is_replay_failure();
            let success = self.settle_completion(completion);
            if ours {
                presented = success;
            }
        }
        Some(presented)
    }
}

// TEMPORARY: experiment switches, removed before review.
pub(super) fn rz(c: char) -> bool {
    static V: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    V.get_or_init(|| std::env::var("INCULAR_RZ").unwrap_or_default())
        .contains(c)
}

#[cfg(test)]
#[path = "../tests/unit/resize.rs"]
mod tests;
