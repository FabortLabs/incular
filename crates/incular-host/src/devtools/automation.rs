//! Authenticated app-local automation. Never synthesizes global OS input.
#[cfg(not(target_arch = "wasm32"))]
use base64::{Engine, engine::general_purpose::STANDARD};
#[cfg(not(target_arch = "wasm32"))]
use incular_core::Offset;
use incular_devtools::{AgentHandle, commands::CommandCompletion};
use incular_devtools_protocol::{DevWindowId, ErrorCode, ResponsePayload, automation::*};
use incular_platform::WindowId;
use incular_runtime::{Application, SemanticsHandle, SimulationError};
#[cfg(not(target_arch = "wasm32"))]
use incular_runtime::{Screenshot, Simulation};
use std::collections::HashMap;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[derive(Default)]
pub(crate) struct AutomationState {
    semantics: HashMap<WindowId, SemanticsHandle>,
    #[cfg(not(target_arch = "wasm32"))]
    busy: Arc<AtomicBool>,
}

#[cfg(not(target_arch = "wasm32"))]
struct BusyGuard(Arc<AtomicBool>);
#[cfg(not(target_arch = "wasm32"))]
impl Drop for BusyGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl AutomationState {
    pub(crate) fn reset(&mut self) {
        self.semantics.clear();
    }

    pub(crate) fn dispatch(
        &mut self,
        application: &mut Application,
        agent: &AgentHandle,
        parameters: &std::collections::BTreeMap<String, String>,
        completion: CommandCompletion,
    ) {
        let request = parameters
            .get("request")
            .filter(|s| parameters.len() == 1 && s.len() <= MAX_REQUEST_BYTES)
            .and_then(|s| serde_json::from_str::<AutomationRequest>(s).ok());
        let Some(request) = request.filter(|r| r.action.valid()) else {
            return finish(completion, failure(AutomationFailure::InvalidInput));
        };
        if matches!(request.action, AutomationAction::Errors) {
            return finish(
                completion,
                AutomationResponse::Errors {
                    errors: agent.telemetry.take_automation_errors(),
                },
            );
        }
        let ids = application.active_window_ids();
        self.semantics.retain(|id, _| ids.contains(id));
        let window = request.window.map_or_else(
            || Some(application.primary_window()),
            |id| ids.iter().copied().find(|w| protocol_id(*w) == id),
        );
        let Some(window) = window.filter(|w| ids.contains(w)) else {
            return finish(completion, failure(AutomationFailure::WindowUnavailable));
        };
        let Some(diag) = application.window_diagnostics(window).filter(|d| d.visible) else {
            return finish(completion, failure(AutomationFailure::WindowUnavailable));
        };
        #[cfg(not(target_arch = "wasm32"))]
        if self.busy.load(Ordering::Acquire) {
            return finish(completion, failure(AutomationFailure::Busy));
        }
        if !self.semantics.contains_key(&window) {
            // Bound the number of retained semantics subscriptions. The
            // active session may change windows without leaking old demand.
            if self.semantics.len() >= MAX_WINDOWS {
                self.semantics.clear();
            }
            if let Some(handle) = application.ensure_semantics(window) {
                self.semantics.insert(window, handle);
            }
        }
        if matches!(request.action, AutomationAction::Screen) {
            let (rows, truncated) = match application.devtools_automation_screen(window) {
                Ok(result) => result,
                Err(err) => return finish(completion, failure(map_error(err))),
            };
            let window = AutomationWindow {
                id: protocol_id(window),
                logical_size: [diag.logical_size.width, diag.logical_size.height],
                scale_factor: diag.scale_factor,
            };
            let windows = ids
                .into_iter()
                .take(MAX_WINDOWS)
                .filter_map(|id| {
                    let d = application.window_diagnostics(id)?;
                    Some(AutomationWindow {
                        id: protocol_id(id),
                        logical_size: [d.logical_size.width, d.logical_size.height],
                        scale_factor: d.scale_factor,
                    })
                })
                .collect();
            let mut screen = AutomationScreen {
                window,
                windows,
                rows,
                truncated,
            };
            while serde_json::to_vec(&screen).is_ok_and(|bytes| bytes.len() > MAX_TEXT_BYTES) {
                if screen.rows.pop().is_none() {
                    break;
                }
                screen.truncated = true;
            }
            return finish(completion, AutomationResponse::Screen { screen });
        }
        // Interactive Simulation still waits synchronously for UI turns.
        // A browser has one UI thread; B6 will provide the async path. Keep
        // read-only Screen and Errors available without ever blocking it.
        #[cfg(target_arch = "wasm32")]
        completion.complete(Err(ErrorCode::Unsupported));
        #[cfg(not(target_arch = "wasm32"))]
        {
            let sim = application
                .simulation()
                .for_window(window)
                .with_automation_timeout(std::time::Duration::from_secs(12));
            // No Simulation call blocks the UI event loop. A disconnected
            // session cannot route a result to a new peer.
            self.busy.store(true, Ordering::Release);
            let guard = BusyGuard(self.busy.clone());
            let handle = application.tokio_handle();
            let worker = handle.spawn_blocking(move || {
                let result = if completion.is_abandoned() {
                    Err(SimulationError::Disconnected)
                } else {
                    let result = execute(&sim, request.action);
                    // A recovered panic may allow the normal input sequence to
                    // finish (including pointer release), but the command still
                    // needs to report a new failure to its caller.
                    sim.automation_panic().map_or(result, Err)
                };
                (completion, result)
            });
            handle.spawn(async move {
                if let Ok((completion, result)) = worker.await
                    && !completion.is_abandoned()
                {
                    let response = match result {
                        Ok(Some((shot, side))) => screenshot(shot, side).await,
                        Ok(None) => AutomationResponse::Done,
                        Err(err) => failure(map_error(err)),
                    };
                    // Publish idle before publishing the result: the next serial
                    // request must not race the old action's guard destructor.
                    drop(guard);
                    finish(completion, response);
                }
            });
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn execute(
    sim: &Simulation,
    action: AutomationAction,
) -> Result<Option<(Screenshot, u32)>, SimulationError> {
    match action {
        AutomationAction::Tap { target } => match target {
            TapTarget::Label { label } => sim.click(label)?,
            TapTarget::Point { x, y } => sim.click_logical(Offset::new(x, y))?,
        },
        AutomationAction::TypeText { text, label } => match label {
            Some(label) => sim.type_into(label, text)?,
            None => sim.type_text(text)?,
        },
        AutomationAction::Scroll { dx, dy, position } => {
            if let Some([x, y]) = position {
                sim.move_mouse_to(Offset::new(x, y))?;
            }
            sim.scroll(Offset::new(dx, dy))?;
        }
        AutomationAction::Screenshot { max_side } => {
            return sim
                .capture_for_automation()
                .map(|shot| Some((shot, max_side)));
        }
        _ => {
            return Err(SimulationError::InvalidInput(
                "unexpected automation request".into(),
            ));
        }
    }
    sim.wait_for_frame()?;
    Ok(None)
}

fn protocol_id(window: WindowId) -> DevWindowId {
    DevWindowId::new(
        u64::from(window.index()) + 1,
        u64::from(window.generation()),
    )
}

fn finish(completion: CommandCompletion, response: AutomationResponse) {
    let result = serde_json::to_string(&response)
        .ok()
        .filter(|json| json.len() <= MAX_RESPONSE_BYTES)
        .map(|json| ResponsePayload::ServiceExtension { json })
        .ok_or(ErrorCode::InternalError);
    completion.complete(result);
}
fn failure(code: AutomationFailure) -> AutomationResponse {
    AutomationResponse::Failure { code }
}
fn map_error(error: SimulationError) -> AutomationFailure {
    match error {
        SimulationError::Disconnected => AutomationFailure::Disconnected,
        SimulationError::Timeout => AutomationFailure::TimedOut,
        SimulationError::WindowNotFound(_)
        | SimulationError::WindowClosed(_)
        | SimulationError::FrameFailed(_) => AutomationFailure::WindowUnavailable,
        SimulationError::ElementNotFound(_) => AutomationFailure::ElementNotFound,
        SimulationError::InvalidInput(_) => AutomationFailure::InvalidInput,
        SimulationError::CaptureUnavailable(_) | SimulationError::Unsupported(_) => {
            AutomationFailure::CaptureUnavailable
        }
        SimulationError::AppPanicked(_) => AutomationFailure::AppPanicked,
    }
}

#[cfg(not(target_arch = "wasm32"))]
async fn screenshot(shot: Screenshot, max_side: u32) -> AutomationResponse {
    let (source_width, source_height) = (shot.width(), shot.height());
    if source_width == 0
        || source_height == 0
        || u64::from(source_width) * u64::from(source_height) > MAX_CAPTURE_PIXELS
    {
        return failure(AutomationFailure::CaptureUnavailable);
    }
    let mut side = max_side.min(source_width.max(source_height));
    loop {
        let divisor = source_width.max(source_height);
        let width = (u64::from(source_width) * u64::from(side) / u64::from(divisor)).max(1) as u32;
        let height =
            (u64::from(source_height) * u64::from(side) / u64::from(divisor)).max(1) as u32;
        let mut rgba8 = Vec::with_capacity(width as usize * height as usize * 4);
        for y in 0..height {
            let sy = u64::from(y) * u64::from(source_height) / u64::from(height);
            for x in 0..width {
                let sx = u64::from(x) * u64::from(source_width) / u64::from(width);
                let start = ((sy * u64::from(source_width) + sx) * 4) as usize;
                rgba8.extend_from_slice(&shot.pixels()[start..start + 4]);
            }
        }
        match (incular_wgpu::CapturedFrame {
            width,
            height,
            rgba8,
        })
        .encode_png_async()
        .await
        {
            Ok(png) if png.len() <= MAX_PNG_BYTES => {
                return AutomationResponse::Screenshot {
                    width,
                    height,
                    source_width,
                    source_height,
                    png_base64: STANDARD.encode(png),
                };
            }
            Ok(_) if side > 64 => side = (side * 3 / 4).max(64),
            _ => return failure(AutomationFailure::CaptureUnavailable),
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/devtools_automation.rs"]
mod tests;
