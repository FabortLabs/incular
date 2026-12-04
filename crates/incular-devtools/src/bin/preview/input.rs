//! The caller-owned stdin pipe is the preview machine control channel.
//! Preference requests never travel through the browser's HTTP listener.

use std::{
    io::{self, BufRead},
    path::PathBuf,
};

use incular_devtools::{
    PreviewPreferences, preview_host_control::PreviewHostControl,
    preview_preferences_service::PreviewPreferencesService,
};
use serde_json::{Value, json};
use tokio::sync::mpsc;

const MAX_REQUEST_BYTES: usize = 64 * 1024;

const CONTROL_RESPONSE: &str = "widget_preview.controlResponse";
const PREFERENCE_RESPONSE: &str = "widget_preview.preferenceResponse";

fn error(id: &Value, code: i32, message: &str) -> Value {
    json!({ "id": id, "error": { "code": code, "message": message } })
}

fn emit(event: &str, response: Value) -> io::Result<()> {
    super::report(true, event, response, "")
}

fn machine_request(
    line: &[u8],
    oversize: bool,
    service: Option<&mut PreviewPreferencesService>,
    restart: Option<&mpsc::Sender<()>>,
) -> io::Result<()> {
    let event = if service.is_some() {
        PREFERENCE_RESPONSE
    } else {
        CONTROL_RESPONSE
    };
    if oversize {
        return emit(
            event,
            error(&Value::Null, -32600, "Preview request is too large"),
        );
    }
    let Ok(request) = serde_json::from_slice::<Value>(line) else {
        return emit(
            event,
            error(&Value::Null, -32700, "Invalid JSON in preview request"),
        );
    };
    let Some(id) = request
        .get("id")
        .filter(|id| id.is_string() || id.is_i64() || id.is_u64())
    else {
        return emit(
            event,
            error(&Value::Null, -32600, "Expected a preview request ID"),
        );
    };
    let Some(method) = request.get("method").and_then(Value::as_str) else {
        return emit(event, error(id, -32600, "Expected a preview method name"));
    };
    let params = request.get("params").unwrap_or(&Value::Null);
    if method == PreviewHostControl::HOT_RESTART {
        let Some(sender) = restart else {
            return emit(
                CONTROL_RESPONSE,
                error(id, -32601, "Preview restart is not enabled"),
            );
        };
        if !params.is_null() && !params.as_object().is_some_and(serde_json::Map::is_empty) {
            return emit(
                CONTROL_RESPONSE,
                error(id, -32602, "Preview restart takes no parameters"),
            );
        }
        let success = json!({ "id": id, "result": { "type": "Success" } });
        return match sender.try_reserve() {
            Ok(permit) => {
                // Publish acceptance before the main loop can observe the
                // command. Rebuild completion is its own machine event.
                emit(CONTROL_RESPONSE, success)?;
                permit.send(());
                Ok(())
            }
            Err(mpsc::error::TrySendError::Full(_)) => emit(CONTROL_RESPONSE, success),
            Err(mpsc::error::TrySendError::Closed(_)) => emit(
                CONTROL_RESPONSE,
                error(id, -32000, "The preview host has stopped"),
            ),
        };
    }
    let response = match service {
        Some(service) => match service.call(method, params) {
            Ok(result) => json!({ "id": id, "result": result }),
            Err(reason) => error(id, reason.code(), &reason.to_string()),
        },
        None => error(id, -32601, "Unknown preview request"),
    };
    emit(event, response)
}

pub(super) fn open_preferences(path: PathBuf) -> io::Result<PreviewPreferencesService> {
    PreviewPreferences::open(path).map(PreviewPreferencesService::new)
}

pub(super) fn requests(
    restart: bool,
    machine: bool,
    mut service: Option<PreviewPreferencesService>,
) -> io::Result<mpsc::Receiver<()>> {
    let (sender, receiver) = mpsc::channel(1);
    std::thread::Builder::new()
        .name("preview command input".into())
        .spawn(move || {
            let mut input = io::stdin().lock();
            let mut candidate = Vec::with_capacity(8);
            let limit = if machine { MAX_REQUEST_BYTES } else { 8 };
            let mut over_limit = false;
            while let Ok(buffer) = input.fill_buf() {
                if buffer.is_empty() || sender.is_closed() {
                    break;
                }
                let consumed = buffer.len();
                for &byte in buffer {
                    if byte == b'\n' {
                        if !over_limit
                            && restart
                            && matches!(candidate.as_slice(), b"restart" | b"restart\r")
                        {
                            // Coalesce restarts while the preceding rebuild is running.
                            let _ = sender.try_send(());
                        } else if machine {
                            // Legacy restart-only sessions still ignore
                            // unrelated text. Opted-in settings sessions
                            // also report malformed nonblank request lines.
                            let first = candidate.iter().find(|byte| !byte.is_ascii_whitespace());
                            if (first == Some(&b'{')
                                || (first.is_some() && service.is_some())
                                || (over_limit && service.is_some()))
                                && machine_request(
                                    &candidate,
                                    over_limit,
                                    service.as_mut(),
                                    restart.then_some(&sender),
                                )
                                .is_err()
                            {
                                return;
                            }
                        }
                        candidate.clear();
                        over_limit = false;
                    } else if candidate.len() < limit {
                        candidate.push(byte);
                    } else {
                        over_limit = true;
                    }
                }
                input.consume(consumed);
            }
        })?;
    Ok(receiver)
}
