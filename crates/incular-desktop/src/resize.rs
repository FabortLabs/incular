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
                // Win32 has not applied an announced size yet. Draw it now,
                // and present when it does.
                let gate = self.windows[&native_id]
                    .surface
                    .present_gate()
                    .filter(|gate| gate.is_announcing())
                    .cloned();
                if let Some(gate) = &gate {
                    gate.arm();
                }
                let t0 = Instant::now();
                for (switch, ms) in [('s', 4), ('S', 8), ('L', 30)] {
                    while rz(switch) && t0.elapsed() < Duration::from_millis(ms) {}
                }
                self.route_window_event(native_id, IncularWindowEvent::redraw_requested(id));
                let presented = self.redraw_window(target, id);
                if let Some(gate) = gate {
                    // Winit reports the size again once it applies. Nothing
                    // is left to do then, unless Win32 chose another one.
                    if self.windows[&native_id].surface.frames_in_flight() == 0
                        || !gate.wait_until_holding(deadline)
                    {
                        gate.open();
                    }
                    return;
                }
                let presented =
                    presented || self.finish_presentations(native_id, deadline) == Some(true);
                if presented {
                    self.platform_services.flush_resize(deadline);
                }
                return;
            }
        }
        self.resize_window(id, size, scale);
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
fn rz(c: char) -> bool {
    static V: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    V.get_or_init(|| std::env::var("INCULAR_RZ").unwrap_or_default())
        .contains(c)
}

#[cfg(test)]
#[path = "../tests/unit/resize.rs"]
mod tests;
