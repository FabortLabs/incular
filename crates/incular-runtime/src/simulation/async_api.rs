use super::*;
use incular_core::time::Instant;
use std::{
    future::{Future, poll_fn},
    pin::Pin,
    task::Poll,
};

pub(crate) enum KeyAction {
    Send {
        state: KeyState,
        key: Option<KeyboardKey>,
        code: Code,
    },
    Press {
        key: Option<KeyboardKey>,
        code: Code,
    },
    ReleaseAll,
}

/// Non-blocking in-process simulation handle. Await its calls on a task,
/// including a browser microtask. Commands start on first poll. Dropping a
/// pending future withdraws an unserviced request; work that already ran
/// is not undone. It uses the application's normal input and frame pipeline.
#[derive(Clone)]
pub struct AsyncSimulation {
    simulation: Simulation,
    timeout: Duration,
    #[cfg(not(target_arch = "wasm32"))]
    timer: tokio::runtime::Handle,
}

#[cfg(not(target_arch = "wasm32"))]
struct Timer(tokio::task::JoinHandle<()>);
#[cfg(not(target_arch = "wasm32"))]
impl Drop for Timer {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl AsyncSimulation {
    pub(crate) fn new(
        simulation: Simulation,
        #[cfg(not(target_arch = "wasm32"))] timer: tokio::runtime::Handle,
    ) -> Self {
        Self {
            simulation,
            timeout: SIMULATION_REPLY_TIMEOUT,
            #[cfg(not(target_arch = "wasm32"))]
            timer,
        }
    }
    /// Set the real monotonic timeout for each command. A manual animation
    /// clock neither shortens nor extends this deadline. Timeouts over
    /// i32::MAX milliseconds are rejected to keep browser timers portable.
    #[must_use]
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }
    #[must_use]
    pub fn for_window(&self, window_id: WindowId) -> Self {
        Self {
            simulation: self.simulation.for_window(window_id),
            ..self.clone()
        }
    }
    #[must_use]
    pub fn window(&self, handle: &WindowHandle) -> Self {
        self.for_window(handle.id())
    }
    #[must_use]
    pub const fn window_id(&self) -> WindowId {
        self.simulation.window_id()
    }
    #[must_use]
    pub fn mouse(&self) -> AsyncSimulationMouse {
        AsyncSimulationMouse {
            simulation: self.clone(),
        }
    }
    #[must_use]
    pub fn keyboard(&self) -> AsyncSimulationKeyboard {
        AsyncSimulationKeyboard {
            simulation: self.clone(),
        }
    }

    async fn request<T>(
        &self,
        build: impl FnOnce(Reply<T>) -> SimulationRequest,
    ) -> Result<T, SimulationError> {
        if self.timeout > Duration::from_millis(i32::MAX as u64) {
            return Err(SimulationError::InvalidInput(
                "simulation timeout exceeds portable timer range".into(),
            ));
        }
        let deadline = Instant::now()
            .checked_add(self.timeout)
            .ok_or_else(|| SimulationError::InvalidInput("simulation timeout overflow".into()))?;
        if self.timeout.is_zero() {
            return Err(SimulationError::Timeout);
        }
        let (sender, mut receiver) = tokio::sync::oneshot::channel();
        self.simulation
            .bridge
            .enqueue(SimulationRequest::AsyncDeadline {
                deadline,
                request: Box::new(build(Reply::Async(sender))),
            })?;
        // The native timer runs on the app's own executor, not whichever
        // executor happens to poll this future. Abort it on completion/drop.
        #[cfg(not(target_arch = "wasm32"))]
        let mut timer = Timer(self.timer.spawn(async move {
            tokio::time::sleep_until(tokio::time::Instant::from_std(deadline)).await;
        }));
        #[cfg(target_arch = "wasm32")]
        let mut timer = std::pin::pin!(crate::executor::sleep(
            deadline.saturating_duration_since(Instant::now())
        ));
        let result = poll_fn(|cx| {
            if let Poll::Ready(result) = Pin::new(&mut receiver).poll(cx) {
                return Poll::Ready(result.unwrap_or(Err(SimulationError::Disconnected)));
            }
            #[cfg(not(target_arch = "wasm32"))]
            if let Poll::Ready(result) = Pin::new(&mut timer.0).poll(cx) {
                return Poll::Ready(Err(if result.is_ok() {
                    SimulationError::Timeout
                } else {
                    SimulationError::Disconnected
                }));
            }
            #[cfg(target_arch = "wasm32")]
            if timer.as_mut().poll(cx).is_ready() {
                return Poll::Ready(Err(SimulationError::Timeout));
            }
            Poll::Pending
        })
        .await;
        // Like local synchronous simulation, always prefer the UI panic
        // record over subsequent stale replies or disconnection.
        self.simulation.bridge.panicked().map_or(result, Err)
    }
    async fn input(&self, event: InputEvent) -> Result<(), SimulationError> {
        self.request(|reply| SimulationRequest::Input {
            window_id: self.window_id(),
            event,
            reply,
        })
        .await
    }
    pub async fn click(&self, label: impl Into<String>) -> Result<(), SimulationError> {
        self.mouse().click(label).await
    }
    pub async fn click_at(&self, position: Offset) -> Result<(), SimulationError> {
        self.click_logical(position).await
    }
    pub async fn click_logical(&self, position: Offset) -> Result<(), SimulationError> {
        self.click_in(position, PointSpace::Logical).await
    }
    pub async fn click_physical(&self, position: Offset) -> Result<(), SimulationError> {
        self.click_in(position, PointSpace::Physical).await
    }
    pub async fn click_in(
        &self,
        position: Offset,
        space: PointSpace,
    ) -> Result<(), SimulationError> {
        self.mouse().click_in(position, space).await
    }
    pub async fn scale_factor(&self) -> Result<f64, SimulationError> {
        self.request(|reply| SimulationRequest::ScaleFactor {
            window_id: self.window_id(),
            reply,
        })
        .await
    }
    pub async fn focus(&self, label: impl Into<String>) -> Result<(), SimulationError> {
        self.request(|reply| SimulationRequest::FocusLabel {
            window_id: self.window_id(),
            label: label.into(),
            reply,
        })
        .await
    }
    pub async fn type_into(
        &self,
        label: impl Into<String>,
        text: impl Into<String>,
    ) -> Result<(), SimulationError> {
        let text = printable_text(text.into())?;
        self.request(|reply| SimulationRequest::AsyncTypeInto {
            window_id: self.window_id(),
            label: label.into(),
            text,
            reply,
        })
        .await
    }
    pub async fn move_mouse_to(&self, position: Offset) -> Result<(), SimulationError> {
        self.mouse().move_to(position).await
    }
    pub async fn scroll(&self, delta: Offset) -> Result<(), SimulationError> {
        self.mouse().scroll(delta).await
    }
    pub async fn key_down(&self, code: Code) -> Result<(), SimulationError> {
        self.keyboard().key_down(code).await
    }
    pub async fn key_up(&self, code: Code) -> Result<(), SimulationError> {
        self.keyboard().key_up(code).await
    }
    pub async fn press(&self, code: Code) -> Result<(), SimulationError> {
        self.keyboard().press(code).await
    }
    pub async fn press_key(&self, key: KeyboardKey, code: Code) -> Result<(), SimulationError> {
        self.keyboard().press_key(key, code).await
    }
    pub async fn type_text(&self, text: impl Into<String>) -> Result<(), SimulationError> {
        self.keyboard().type_text(text).await
    }
    pub async fn release_all_keys(&self) -> Result<(), SimulationError> {
        self.keyboard().release_all().await
    }
    /// Await a presentation after the request is serviced, not a wall sleep.
    pub async fn wait_for_frame(&self) -> Result<(), SimulationError> {
        self.request(|reply| SimulationRequest::WaitForFrame {
            window_id: self.window_id(),
            reply,
        })
        .await
    }
    /// Await an admitted real surface capture. A browser does not yet
    /// support full-window asynchronous readback; offscreen picture capture
    /// is a different operation and never substituted here.
    pub async fn capture(&self) -> Result<Screenshot, SimulationError> {
        if cfg!(target_arch = "wasm32") {
            return Err(SimulationError::Unsupported("browser full-window capture"));
        }
        self.request(|reply| SimulationRequest::Capture {
            window_id: self.window_id(),
            reply,
        })
        .await
    }
    pub async fn query_gpu_resources(&self) -> Result<GpuResourceSummary, SimulationError> {
        if cfg!(any(target_os = "android", target_os = "ios")) {
            return Err(SimulationError::Unsupported("mobile GPU resource query"));
        }
        self.request(|reply| SimulationRequest::GpuResources {
            window_id: self.window_id(),
            reply,
        })
        .await
    }
}

fn printable_text(text: String) -> Result<String, SimulationError> {
    if text.chars().any(char::is_control) {
        Err(SimulationError::InvalidInput(
            "type_text accepts printable committed text; use press for commands".into(),
        ))
    } else {
        Ok(text)
    }
}

/// Async primary-pointer commands.
#[derive(Clone)]
pub struct AsyncSimulationMouse {
    simulation: AsyncSimulation,
}
impl AsyncSimulationMouse {
    async fn pointer(&self, phase: PointerPhase, position: Offset) -> Result<(), SimulationError> {
        self.simulation
            .input(InputEvent::Pointer { phase, position })
            .await
    }
    pub async fn move_to(&self, position: Offset) -> Result<(), SimulationError> {
        self.pointer(PointerPhase::Move, position).await
    }
    pub async fn down(&self, position: Offset) -> Result<(), SimulationError> {
        self.pointer(PointerPhase::Down, position).await
    }
    pub async fn up(&self, position: Offset) -> Result<(), SimulationError> {
        self.pointer(PointerPhase::Up, position).await
    }
    pub async fn click(&self, label: impl Into<String>) -> Result<(), SimulationError> {
        self.simulation
            .request(|reply| SimulationRequest::ClickLabel {
                window_id: self.simulation.window_id(),
                label: label.into(),
                reply,
            })
            .await
    }
    pub async fn click_at(&self, position: Offset) -> Result<(), SimulationError> {
        self.click_logical(position).await
    }
    pub async fn click_logical(&self, position: Offset) -> Result<(), SimulationError> {
        self.click_in(position, PointSpace::Logical).await
    }
    pub async fn click_physical(&self, position: Offset) -> Result<(), SimulationError> {
        self.click_in(position, PointSpace::Physical).await
    }
    pub async fn click_in(
        &self,
        position: Offset,
        space: PointSpace,
    ) -> Result<(), SimulationError> {
        self.simulation
            .request(|reply| SimulationRequest::ClickAt {
                window_id: self.simulation.window_id(),
                position,
                space,
                reply,
            })
            .await
    }
    pub async fn scroll(&self, delta: Offset) -> Result<(), SimulationError> {
        self.simulation.input(InputEvent::Scroll { delta }).await
    }
}

/// Async physical-key and committed-text commands. Press is an atomic
/// down/up request; cancellation cannot strand half of a two-key event.
#[derive(Clone)]
pub struct AsyncSimulationKeyboard {
    simulation: AsyncSimulation,
}
impl AsyncSimulationKeyboard {
    async fn key(&self, action: KeyAction) -> Result<(), SimulationError> {
        self.simulation
            .request(|reply| SimulationRequest::AsyncKey {
                window_id: self.simulation.window_id(),
                keyboard: self.simulation.simulation.keyboard.clone(),
                action,
                reply,
            })
            .await
    }
    pub async fn key_down(&self, code: Code) -> Result<(), SimulationError> {
        self.key(KeyAction::Send {
            state: KeyState::Down,
            key: None,
            code,
        })
        .await
    }
    pub async fn key_up(&self, code: Code) -> Result<(), SimulationError> {
        self.key(KeyAction::Send {
            state: KeyState::Up,
            key: None,
            code,
        })
        .await
    }
    pub async fn press(&self, code: Code) -> Result<(), SimulationError> {
        self.key(KeyAction::Press { key: None, code }).await
    }
    pub async fn press_key(&self, key: KeyboardKey, code: Code) -> Result<(), SimulationError> {
        self.key(KeyAction::Press {
            key: Some(key),
            code,
        })
        .await
    }
    pub async fn type_text(&self, text: impl Into<String>) -> Result<(), SimulationError> {
        self.simulation
            .input(InputEvent::Text(printable_text(text.into())?))
            .await
    }
    pub async fn release_all(&self) -> Result<(), SimulationError> {
        self.key(KeyAction::ReleaseAll).await
    }
}
