#![cfg(target_arch = "wasm32")]
use incular_devtools::{AgentHandle, relay::spawn_browser, target_info};
use incular_devtools_protocol::{ErrorCode, RequestMethod, ResponsePayload, TargetEvent};
use std::{cell::RefCell, sync::Arc};
use wasm_bindgen::prelude::*;
thread_local! {
    static AGENT: RefCell<Option<AgentHandle>> = const { RefCell::new(None) };
}
fn pump() {
    AGENT.with(|slot| {
        let slot = slot.borrow();
        let Some(agent) = slot.as_ref() else { return };
        let _ = agent.commands.take_session_cleanup();
        while let Some(command) = agent.commands.try_next() {
            let response = match command.body {
                RequestMethod::GetTargetInfo => {
                    let _ = agent.telemetry.try_push(TargetEvent::ServiceEvent {
                        kind: incular_devtools_protocol::http_activity::LOCAL_HTTP_ACTIVITY_EVENT
                            .into(),
                        json: "{\"path\":\"/SYNTHETIC_LOCAL_ONLY\"}".into(),
                    });
                    let _ = agent.telemetry.try_push(TargetEvent::Log {
                        level: "info".into(),
                        target: "fixture".into(),
                        message: "safe sentinel".into(),
                    });
                    Ok(ResponsePayload::TargetInfo(Box::new(target_info(
                        "browser-fixture",
                        vec![],
                    ))))
                }
                _ => Err(ErrorCode::Unsupported),
            };
            command.completion.complete(response);
        }
        let _ = agent.commands.acknowledge_wake();
    });
}
#[wasm_bindgen(start)]
pub fn start() {
    let agent = spawn_browser(Arc::new(|| {
        wasm_bindgen_futures::spawn_local(async { pump() })
    }))
    .expect("debug localhost relay");
    assert!(
        spawn_browser(Arc::new(|| {})).is_none(),
        "one target per page"
    );
    AGENT.with(|slot| *slot.borrow_mut() = Some(agent));
}
#[wasm_bindgen]
pub fn stop() {
    AGENT.with(|slot| {
        if let Some(agent) = slot.borrow().as_ref() {
            agent.stop();
        }
    });
}
