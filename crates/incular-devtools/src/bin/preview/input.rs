//! The caller-owned stdin pipe is the preview machine control channel.
//! Preference requests never travel through the browser's HTTP listener.

use std::{
    io::{self, BufRead},
    path::PathBuf,
};

use incular_devtools::{
    PreviewPreferences, preview_preferences_service::PreviewPreferencesService,
};
use serde_json::{Value, json};
use tokio::sync::mpsc;

const MAX_REQUEST_BYTES: usize = 64 * 1024;

pub(super) fn preferences_response(service: &mut PreviewPreferencesService, line: &[u8]) -> Value {
    let error = |id: Value, code, message: &str| json!({ "id": id, "error": { "code": code, "message": message } });
    let Ok(request) = serde_json::from_slice::<Value>(line) else {
        return error(Value::Null, -32700, "Invalid JSON in preview request");
    };
    let Some(id) = request
        .get("id")
        .filter(|id| id.is_string() || id.is_i64() || id.is_u64())
    else {
        return error(Value::Null, -32600, "Expected a preview request ID");
    };
    let Some(method) = request.get("method").and_then(Value::as_str) else {
        return error(id.clone(), -32600, "Expected a preview method name");
    };
    match service.call(method, request.get("params").unwrap_or(&Value::Null)) {
        Ok(result) => json!({ "id": id, "result": result }),
        Err(reason) => error(id.clone(), reason.code(), &reason.to_string()),
    }
}

pub(super) fn open_preferences(path: PathBuf) -> io::Result<PreviewPreferencesService> {
    PreviewPreferences::open(path).map(PreviewPreferencesService::new)
}

pub(super) fn requests(
    restart: bool,
    mut service: Option<PreviewPreferencesService>,
) -> io::Result<mpsc::Receiver<()>> {
    let (sender, receiver) = mpsc::channel(1);
    std::thread::Builder::new()
        .name("preview command input".into())
        .spawn(move || {
            let mut input = io::stdin().lock();
            let mut candidate = Vec::with_capacity(8);
            let limit = if service.is_some() {
                MAX_REQUEST_BYTES
            } else {
                8
            };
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
                        } else if let Some(service) = &mut service {
                            let response = if over_limit {
                                json!({ "id": null, "error": {
                                    "code": -32600, "message": "Preview request is too large"
                                } })
                            } else if candidate.iter().all(u8::is_ascii_whitespace) {
                                candidate.clear();
                                continue;
                            } else {
                                preferences_response(service, &candidate)
                            };
                            if super::report(
                                true,
                                "widget_preview.preferenceResponse",
                                response,
                                "",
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
