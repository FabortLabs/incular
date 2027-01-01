//! Local authenticated DevTools client. No generic commands, filesystem
//! requests, remote endpoint, or session takeover.
use crate::{
    cli::{AppArgs, McpArgs},
    desktop,
    project::Project,
};
use incular_devtools_protocol::{self as protocol, automation::*};
use std::{
    io::Read,
    net::{Ipv4Addr, SocketAddr, TcpStream},
    path::Path,
    process::Child,
    time::{Duration, Instant},
};
use tungstenite::{Message as Ws, WebSocket, protocol::WebSocketConfig};

pub(crate) type Outcome<T> = Result<T, &'static str>;
const START_TIMEOUT: Duration = Duration::from_secs(45);
const IO_TIMEOUT: Duration = Duration::from_secs(15);
const BUSY: &str = "SessionBusy: another DevTools client is attached; disconnect it first.";
const CONNECTION: &str = "The local DevTools connection is unavailable or timed out.";

pub(crate) struct Session {
    child: Option<Child>,
    client: Client,
    exit_reported: bool,
}

impl Session {
    pub(crate) fn start(args: &McpArgs) -> Outcome<Self> {
        if let Some(pid) = args.attach_pid {
            return Ok(Self {
                child: None,
                client: Client::connect_pid(pid)?,
                exit_reported: false,
            });
        }
        Self::launch(&args.app, &args.args)
    }

    pub(crate) fn launch(app: &AppArgs, args: &[String]) -> Outcome<Self> {
        let project = Project::find(&app.selection()).map_err(|error| {
            eprintln!("MCP app selection failed: {error:#}");
            "Could not select the configured Incular application."
        })?;
        let mut child =
            desktop::automation_command(&project, app.profile(), app.features.as_deref(), args)
                .and_then(|mut command| Ok(command.spawn()?))
                .map_err(|error| {
                    eprintln!("MCP launch failed: {error:#}");
                    "Could not build or launch the configured app; see local stderr."
                })?;
        let pid = child.id();
        let deadline = Instant::now() + START_TIMEOUT;
        loop {
            match Client::connect_pid(pid) {
                Ok(client) => {
                    return Ok(Self {
                        child: Some(child),
                        client,
                        exit_reported: false,
                    });
                }
                Err(BUSY) => {
                    stop_child(&mut child);
                    return Err(BUSY);
                }
                Err(_) => {}
            }
            if child.try_wait().ok().flatten().is_some() {
                return Err("The application exited before its DevTools session became ready.");
            }
            if Instant::now() >= deadline {
                stop_child(&mut child);
                return Err(
                    "The application did not register a DevTools session; verify it supports the automation service.",
                );
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    pub(crate) fn attached_only(&self) -> bool {
        self.child.is_none()
    }
    pub(crate) fn request(&mut self, request: AutomationRequest) -> Outcome<AutomationResponse> {
        let errors = matches!(request.action, AutomationAction::Errors);
        if let Some(response) = self.exited(errors) {
            return Ok(response);
        }
        let result = self.client.request(request);
        if result.is_err()
            && let Some(response) = self.exited(errors)
        {
            return Ok(response);
        }
        result
    }

    fn exited(&mut self, errors: bool) -> Option<AutomationResponse> {
        let status = self.child.as_mut()?.try_wait().ok().flatten()?;
        if !errors {
            return Some(AutomationResponse::Failure {
                code: AutomationFailure::Disconnected,
            });
        }
        let entries = if self.exit_reported {
            Vec::new()
        } else {
            self.exit_reported = true;
            if status.success() {
                Vec::new()
            } else {
                vec![AutomationErrorRecord {
                    summary:
                        "Owned application exited unsuccessfully (raw process output withheld)."
                            .into(),
                }]
            }
        };
        Some(AutomationResponse::Errors {
            errors: AutomationErrors {
                entries,
                dropped: 0,
            },
        })
    }
}

fn stop_child(child: &mut Child) -> bool {
    if child.try_wait().ok().flatten().is_none() {
        let _ = child.kill();
    }
    child.wait().is_ok()
}
impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.client.socket.close(None);
        if let Some(mut child) = self.child.take()
            && stop_child(&mut child)
            && let Some(dir) = discovery_dir()
        {
            // A forcibly stopped owned child cannot drop its discovery
            // lease. Never remove an attached or replacement target's file.
            cleanup_record(
                &dir.join(format!("session-{}.json", self.client.record.port)),
                &self.client.record,
            );
        }
    }
}

struct Client {
    socket: WebSocket<TcpStream>,
    next_id: u64,
    record: protocol::DiscoveryRecord,
}

impl Client {
    fn connect_pid(pid: u32) -> Outcome<Self> {
        let dir = discovery_dir().ok_or(CONNECTION)?;
        let mut records = discovery(&dir, pid);
        records.sort_by_key(|r| std::cmp::Reverse(r.started_unix_ms));
        for record in records.into_iter().take(4) {
            match Self::connect(record) {
                Ok(client) => return Ok(client),
                Err(BUSY) => return Err(BUSY),
                Err(_) => {}
            }
        }
        Err(CONNECTION)
    }
    fn connect(record: protocol::DiscoveryRecord) -> Outcome<Self> {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, record.port));
        let stream = TcpStream::connect_timeout(&address, Duration::from_millis(500))
            .map_err(|_| CONNECTION)?;
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .map_err(|_| CONNECTION)?;
        stream
            .set_write_timeout(Some(Duration::from_secs(3)))
            .map_err(|_| CONNECTION)?;
        let config = WebSocketConfig {
            max_message_size: Some(2 * 1024 * 1024),
            max_frame_size: Some(2 * 1024 * 1024),
            ..Default::default()
        };
        let mut socket = tungstenite::client::client_with_config(
            format!("ws://{address}"),
            stream,
            Some(config),
        )
        .map_err(|_| CONNECTION)?
        .0;
        let hello = protocol::Hello {
            protocol_version: protocol::PROTOCOL_VERSION,
            devtools_version: protocol::DEVTOOLS_VERSION.into(),
            kind: protocol::PeerKind::Devtools,
            auth_token: record.auth_token.clone(),
            take_over: false,
        };
        socket
            .send(Ws::Text(
                serde_json::to_string(&hello).map_err(|_| CONNECTION)?,
            ))
            .map_err(|_| CONNECTION)?;
        let mut client = Self {
            socket,
            next_id: 1,
            record,
        };
        let response = client.receive(Instant::now() + Duration::from_secs(3), 0)?;
        match response {
            protocol::ResponsePayload::TargetInfo(info)
                if info.pid == client.record.pid
                    && info.protocol_version == protocol::PROTOCOL_VERSION =>
            {
                Ok(client)
            }
            _ => Err(CONNECTION),
        }
    }
    fn request(&mut self, request: AutomationRequest) -> Outcome<AutomationResponse> {
        if !request.action.valid() {
            return Err("Invalid or oversized automation input.");
        }
        let request = serde_json::to_string(&request).map_err(|_| "Invalid automation request.")?;
        if request.len() > MAX_REQUEST_BYTES {
            return Err("Automation request exceeds the byte budget.");
        }
        let id = self.next_id;
        self.next_id = self.next_id.checked_add(1).ok_or(CONNECTION)?;
        let message = protocol::Message::Request {
            request_id: id,
            body: protocol::RequestMethod::CallServiceExtension {
                name: AUTOMATION_SERVICE.into(),
                parameters: [("request".into(), request)].into_iter().collect(),
            },
        };
        self.socket
            .send(Ws::Text(
                serde_json::to_string(&message).map_err(|_| CONNECTION)?,
            ))
            .map_err(|_| CONNECTION)?;
        match self.receive(Instant::now() + IO_TIMEOUT, id)? {
            protocol::ResponsePayload::ServiceExtension { json }
                if json.len() <= MAX_RESPONSE_BYTES =>
            {
                serde_json::from_str(&json)
                    .map_err(|_| "Invalid automation response; update the app and CLI together.")
            }
            _ => Err("This application does not support the automation service."),
        }
    }
    fn receive(&mut self, deadline: Instant, id: u64) -> Outcome<protocol::ResponsePayload> {
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(CONNECTION);
            }
            self.socket
                .get_mut()
                .set_read_timeout(Some(remaining))
                .map_err(|_| CONNECTION)?;
            match self.socket.read().map_err(|_| CONNECTION)? {
                Ws::Text(text) => match serde_json::from_str::<protocol::Message>(&text)
                    .map_err(|_| CONNECTION)?
                {
                    protocol::Message::Response {
                        request_id,
                        payload,
                    } if request_id == id => {
                        return payload.map_err(|code| match code {
                            protocol::ErrorCode::SessionBusy => BUSY,
                            protocol::ErrorCode::Unsupported => {
                                "This application does not support the automation service."
                            }
                            _ => "The DevTools target rejected the automation request.",
                        });
                    }
                    protocol::Message::Rejection {
                        code: protocol::ErrorCode::SessionBusy,
                        ..
                    } => return Err(BUSY),
                    protocol::Message::Rejection { .. } => return Err(CONNECTION),
                    _ => {}
                },
                Ws::Close(_) => return Err(CONNECTION),
                Ws::Ping(_) => self.socket.flush().map_err(|_| CONNECTION)?,
                _ => {}
            }
        }
    }
}

fn discovery_dir() -> Option<std::path::PathBuf> {
    directories::ProjectDirs::from("dev", "incular", "incular-devtools")
        .map(|dirs| dirs.data_dir().join("sessions"))
}

fn read_record(path: &Path) -> Option<protocol::DiscoveryRecord> {
    if !std::fs::symlink_metadata(path).ok()?.file_type().is_file() {
        return None;
    }
    let mut data = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(65_537)
        .read_to_end(&mut data)
        .ok()?;
    if data.len() > 65_536 {
        return None;
    }
    serde_json::from_slice(&data).ok()
}

fn cleanup_record(path: &Path, expected: &protocol::DiscoveryRecord) {
    if read_record(path).as_ref() == Some(expected) {
        let _ = std::fs::remove_file(path);
    }
}

fn discovery(dir: &Path, pid: u32) -> Vec<protocol::DiscoveryRecord> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .take(128)
        .filter_map(|entry| {
            let entry = entry.ok()?;
            if !entry.file_type().ok()?.is_file() {
                return None;
            }
            let name = entry.file_name();
            let name = name.to_str()?;
            let port = name
                .strip_prefix("session-")?
                .strip_suffix(".json")?
                .parse::<u16>()
                .ok()?;
            let r = read_record(&entry.path())?;
            (r.pid == pid
                && r.port == port
                && port != 0
                && r.protocol_version == protocol::PROTOCOL_VERSION
                && r.auth_token.len() == 32
                && r.auth_token.bytes().all(|b| b.is_ascii_hexdigit()))
            .then_some(r)
        })
        .collect()
}

pub(crate) fn app_handle() -> Outcome<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| "Could not allocate an app handle.")?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleanup_only_removes_the_exact_finished_owned_registration() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session-1.json");
        let record = protocol::DiscoveryRecord {
            pid: 1,
            app_name: "old".into(),
            port: 1,
            auth_token: "a".repeat(32),
            started_unix_ms: 1,
            protocol_version: protocol::PROTOCOL_VERSION,
        };
        let replacement = protocol::DiscoveryRecord {
            auth_token: "b".repeat(32),
            started_unix_ms: 2,
            ..record.clone()
        };
        std::fs::write(&path, serde_json::to_vec(&replacement).unwrap()).unwrap();
        cleanup_record(&path, &record);
        assert_eq!(read_record(&path), Some(replacement));
        std::fs::write(&path, serde_json::to_vec(&record).unwrap()).unwrap();
        cleanup_record(&path, &record);
        assert!(!path.exists());
    }
}
