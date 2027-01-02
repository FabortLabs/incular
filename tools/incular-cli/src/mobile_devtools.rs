//! Explicit debug-only mobile DevTools. The credential is delivered to the
//! app's private sandbox, not a launch argument, log or public socket.

use crate::{
    Attach,
    android::{Device, Sdk},
    ios,
    project::Project,
};
use anyhow::{Context, Result, bail, ensure};
use incular_devtools_protocol::{
    PROTOCOL_VERSION,
    local_discovery::{DiscoveryFileEntry, DiscoveryRegistration, register_session, sessions_dir},
    mobile::{
        LAUNCH_FILE, LEASE_ACCEPTED, LEASE_TIMEOUT_SECS, LEASE_VERSION, LaunchRequest, LeaseHello,
        MAX_RENDEZVOUS_BYTES, READY_FILE, Ready,
    },
};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tungstenite::Message;

const COMMAND_TIMEOUT: Duration = Duration::from_secs(10);
const WAIT_TICK: Duration = Duration::from_millis(200);
static INTERRUPTED: AtomicBool = AtomicBool::new(false);

fn random_hex() -> Result<String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes)
        .map_err(|_| anyhow::anyhow!("secure mobile DevTools entropy unavailable"))?;
    Ok(hex(&bytes))
}
fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}
fn launch_request() -> Result<LaunchRequest> {
    Ok(LaunchRequest {
        host_pid: std::process::id(),
        nonce: random_hex()?,
        auth_token: random_hex()?,
    })
}

/// Same host/user cannot run two private launch transactions for one app.
/// OS file locks release even after process death; no stale lock owner.
fn lock(identity: &str) -> Result<File> {
    let root = sessions_dir().context("DevTools discovery directory unavailable")?;
    let locks = root
        .parent()
        .context("invalid DevTools discovery directory")?
        .join("mobile-locks");
    fs::create_dir_all(&locks)?;
    let name = format!("{}.lock", hex(&Sha256::digest(identity.as_bytes())));
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(locks.join(name))?;
    file.try_lock()
        .map_err(|_| anyhow::anyhow!("another CLI is preparing or inspecting this mobile app"))?;
    Ok(file)
}

/// Acquired before install/restart, so a second CLI on the same computer
/// cannot kill an already leased app while trying to install its own APK.
pub(crate) struct LaunchGuard {
    _lock: File,
    _interrupt: Interrupt,
}

pub(crate) fn android_guard(project: &Project, device: &Device) -> Result<LaunchGuard> {
    require_local_adb()?;
    let id = &project.config.id;
    ensure!(
        !id.is_empty()
            && id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_')),
        "invalid Android application id for private debug launch"
    );
    Ok(LaunchGuard {
        _lock: lock(&format!("android:{}:{id}", device.serial))?,
        _interrupt: Interrupt::install()?,
    })
}

pub(crate) fn simulator_guard(project: &Project) -> Result<LaunchGuard> {
    ensure!(
        cfg!(target_os = "macos"),
        "iOS simulator DevTools requires macOS and Xcode; physical iPhone USB tunnels are unsupported"
    );
    Ok(LaunchGuard {
        _lock: lock(&format!("ios:booted:{}", project.config.ios_bundle_id()))?,
        _interrupt: Interrupt::install()?,
    })
}

/// Captures only bounded output; never includes command stdout/stderr or
/// stdin in errors (the launch request has a secret). A failed tool cannot
/// keep a debug setup hanging indefinitely.
fn bounded_command(mut command: Command, input: Option<&[u8]>, limit: usize) -> Result<Vec<u8>> {
    command
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = ChildGuard(
        command
            .spawn()
            .context("cannot launch mobile DevTools platform tool")?,
    );
    if let Some(input) = input {
        child
            .0
            .stdin
            .take()
            .context("mobile launch input unavailable")?
            .write_all(input)?;
    }
    let stdout = child
        .0
        .stdout
        .take()
        .context("mobile launch output unavailable")?;
    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    let _ = thread::Builder::new()
        .name("incular-mobile-tool".into())
        .spawn(move || {
            let mut bytes = Vec::new();
            let result = stdout
                .take(limit as u64 + 1)
                .read_to_end(&mut bytes)
                .map(|_| bytes);
            let _ = sender.send(result);
        })?;
    let until = Instant::now() + COMMAND_TIMEOUT;
    let status = loop {
        if let Some(status) = child.0.try_wait()? {
            break status;
        }
        if Instant::now() >= until {
            bail!("mobile DevTools platform tool interrupted or timed out");
        }
        thread::sleep(Duration::from_millis(25));
    };
    ensure!(
        status.success(),
        "mobile DevTools platform tool failed ({status})"
    );
    let bytes = receiver
        .recv_timeout(until.saturating_duration_since(Instant::now()))
        .context("mobile DevTools platform output timed out")??;
    ensure!(
        bytes.len() <= limit,
        "mobile DevTools platform output exceeds its bound"
    );
    Ok(bytes)
}

struct ChildGuard(Child);
impl Drop for ChildGuard {
    fn drop(&mut self) {
        if self.0.try_wait().ok().flatten().is_none() {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

/// No raw TCP handshake or metadata is ever exposed before the exact
/// mobile launch token is checked by the app. EOF revokes the app target.
struct Lease {
    socket: tungstenite::WebSocket<TcpStream>,
    _registration: DiscoveryRegistration,
}
impl Lease {
    fn connect(port: u16, request: &LaunchRequest, app_name: &str) -> Result<Self> {
        ensure!(
            request.valid() && request.host_pid == std::process::id(),
            "invalid mobile DevTools launch identity"
        );
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let stream = TcpStream::connect_timeout(&address, Duration::from_secs(3))
            .context("mobile DevTools local endpoint unavailable")?;
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        stream.set_write_timeout(Some(Duration::from_secs(5)))?;
        let config = tungstenite::protocol::WebSocketConfig {
            max_frame_size: Some(MAX_RENDEZVOUS_BYTES),
            max_message_size: Some(MAX_RENDEZVOUS_BYTES),
            ..Default::default()
        };
        let (mut socket, _) = tungstenite::client::client_with_config(
            format!("ws://127.0.0.1:{port}"),
            stream,
            Some(config),
        )
        .map_err(|_| anyhow::anyhow!("mobile DevTools WebSocket upgrade failed"))?;
        socket
            .send(Message::Text(serde_json::to_string(&LeaseHello {
                mobile_lease: LEASE_VERSION,
                auth_token: request.auth_token.clone(),
            })?))
            .map_err(|_| anyhow::anyhow!("mobile DevTools lease send failed"))?;
        ensure!(
            matches!(socket.read(), Ok(Message::Text(text)) if text == LEASE_ACCEPTED),
            "mobile DevTools lease rejected"
        );
        socket.get_mut().set_read_timeout(Some(WAIT_TICK))?;
        let registration = register_session(DiscoveryFileEntry {
            pid: std::process::id(),
            app_name: app_name.chars().take(128).collect(),
            port,
            auth_token: request.auth_token.clone(),
            started_unix_ms: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_millis() as u64),
            protocol_version: PROTOCOL_VERSION,
        })?;
        Ok(Self {
            socket,
            _registration: registration,
        })
    }

    fn wait(mut self, mut logs: Option<ChildGuard>) -> Result<()> {
        eprintln!(
            "Mobile DevTools target is ready. Open the DevTools UI; Ctrl-C ends this debug session."
        );
        while !INTERRUPTED.load(Ordering::Relaxed) {
            if let Some(logs) = &mut logs
                && logs.0.try_wait()?.is_some()
            {
                break;
            }
            match self.socket.read() {
                Ok(Message::Ping(_) | Message::Pong(_)) => {
                    if self.socket.flush().is_err() {
                        break;
                    }
                }
                Err(tungstenite::Error::Io(error))
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                    ) => {}
                _ => break,
            }
        }
        // A hard process death also closes the TCP socket, ending the app
        // listener. The per-user record's PID is only ever this local CLI.
        let _ = self.socket.close(None);
        drop(self);
        drop(logs);
        Ok(())
    }
}

fn wait_ready(request: &LaunchRequest, mut read: impl FnMut() -> Option<Vec<u8>>) -> Result<Ready> {
    // App startup must have time to initialize, before its own lease timer.
    let deadline = Instant::now() + Duration::from_secs(LEASE_TIMEOUT_SECS + 15);
    while Instant::now() < deadline && !INTERRUPTED.load(Ordering::Relaxed) {
        if let Some(bytes) = read()
            && bytes.len() <= MAX_RENDEZVOUS_BYTES
            && let Ok(ready) = serde_json::from_slice::<Ready>(&bytes)
            && ready.matches(request)
        {
            return Ok(ready);
        }
        thread::sleep(WAIT_TICK);
    }
    bail!("mobile DevTools readiness unavailable (debug feature/sandbox/target startup)");
}

// Do not let a custom remote adb server create a listener on another host.
// adb's socket_spec_listen uses a loopback server for the explicit localhost
// form even if the local server was started with -a.
pub(crate) fn require_local_adb() -> Result<()> {
    for variable in [
        "ADB_SERVER_SOCKET",
        "ANDROID_ADB_SERVER_ADDRESS",
        "ANDROID_ADB_SERVER_PORT",
    ] {
        ensure!(
            std::env::var_os(variable).is_none(),
            "mobile DevTools does not support a custom ADB server"
        );
    }
    Ok(())
}

#[derive(Clone)]
struct Android {
    adb: PathBuf,
    serial: String,
    app_id: String,
}
impl Android {
    fn command(&self) -> Command {
        let mut command = Command::new(&self.adb);
        command
            .args(["-H", "localhost", "-s", &self.serial])
            .env_remove("ADB_TRACE");
        command
    }

    fn sandbox(&self, script: &str) -> Command {
        // App id validated before creating Android. Script is generated
        // solely from fixed private filenames and a hexadecimal nonce.
        let mut command = self.command();
        command
            .args(["shell", "-T"])
            .arg(format!("run-as {} sh -c '{script}'", self.app_id));
        command
    }

    fn prepare(&self, request: &LaunchRequest) -> Result<()> {
        let mut stop = self.command();
        stop.args(["shell", "am", "force-stop", &self.app_id]);
        bounded_command(stop, None, 1024)?;
        let temp = format!("files/{LAUNCH_FILE}.{}", request.nonce);
        let script =
            format!("umask 077; mkdir -p files && cat > {temp} && mv {temp} files/{LAUNCH_FILE}");
        bounded_command(
            self.sandbox(&script),
            Some(&serde_json::to_vec(request)?),
            1024,
        )?;
        Ok(())
    }

    fn ready(&self) -> Option<Vec<u8>> {
        bounded_command(
            self.sandbox(&format!(
                "head -c {} files/{READY_FILE}",
                MAX_RENDEZVOUS_BYTES + 1
            )),
            None,
            MAX_RENDEZVOUS_BYTES,
        )
        .ok()
    }

    fn cleanup(&self, request: &LaunchRequest) {
        // Conditional cleanup protects a request from a different launch.
        let script = format!(
            "rm -f files/{LAUNCH_FILE}.{nonce}; if grep -Fq {nonce} files/{LAUNCH_FILE} 2>/dev/null; then rm -f files/{LAUNCH_FILE}; fi; if grep -Fq {nonce} files/{READY_FILE} 2>/dev/null; then rm -f files/{READY_FILE}; fi",
            nonce = request.nonce
        );
        let _ = bounded_command(self.sandbox(&script), None, 1024);
    }
}

struct AndroidRequest<'a> {
    android: &'a Android,
    request: &'a LaunchRequest,
}
impl Drop for AndroidRequest<'_> {
    fn drop(&mut self) {
        self.android.cleanup(self.request);
    }
}

struct Forward<'a> {
    android: &'a Android,
    local: u16,
    remote: u16,
}
impl<'a> Forward<'a> {
    fn open(android: &'a Android, port: u16) -> Result<Self> {
        // AOSP parse_tcp_socket_spec accepts bare tcp:0, but its hostname
        // parser rejects port 0. Bare tcp:0 is unsafe with adb -a. Pick a
        // nonzero ephemeral candidate with the OS, release it just before
        // --no-rebind and retry a bind race without ever widening the host.
        for _ in 0..4 {
            let reservation = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
            let local = reservation.local_addr()?.port();
            let mut command = android.command();
            command.args([
                "forward",
                "--no-rebind",
                &format!("tcp:localhost:{local}"),
                &format!("tcp:{port}"),
            ]);
            drop(reservation);
            if bounded_command(command, None, 128).is_ok() {
                return Ok(Self {
                    android,
                    local,
                    remote: port,
                });
            }
        }
        bail!("ADB could not establish an explicit localhost forward")
    }
}
impl Drop for Forward<'_> {
    fn drop(&mut self) {
        let mut listing = self.android.command();
        listing.args(["forward", "--list"]);
        let Ok(bytes) = bounded_command(listing, None, 64 * 1024) else {
            return;
        };
        let local = format!("tcp:{}", self.local);
        let named = format!("tcp:localhost:{}", self.local);
        let remote = format!("tcp:{}", self.remote);
        // Some ADB versions canonicalize even a named endpoint to tcp:PORT.
        // Remove the exact listed name only if this serial/remote still owns it.
        let output = String::from_utf8_lossy(&bytes);
        let mut matching = output.lines().filter_map(|line| {
            let mut words = line.split_whitespace();
            let serial = words.next()?;
            let endpoint = words.next()?;
            let target = words.next()?;
            (words.next().is_none()
                && serial == self.android.serial
                && (endpoint == local || endpoint == named)
                && target == remote)
                .then_some(endpoint)
        });
        if let Some(endpoint) = matching.next()
            && matching.next().is_none()
        {
            let mut remove = self.android.command();
            remove.args(["forward", "--remove", endpoint]);
            let _ = bounded_command(remove, None, 1024);
        }
    }
}

pub(crate) fn android(
    project: &Project,
    sdk: &Sdk,
    device: &Device,
    attach: &Attach,
    _guard: LaunchGuard,
) -> Result<()> {
    let id = &project.config.id;
    let android = Android {
        adb: sdk.adb(),
        serial: device.serial.clone(),
        app_id: id.clone(),
    };
    let request = launch_request()?;
    let _cleanup = AndroidRequest {
        android: &android,
        request: &request,
    };
    android.prepare(&request)?;
    let mut start = android.command();
    start.args([
        "shell",
        "am",
        "start",
        "-n",
        &format!("{id}/dev.incular.IncularActivity"),
    ]);
    let _ = bounded_command(start, None, 16 * 1024)?;
    let ready = wait_ready(&request, || android.ready())?;
    let forward = Forward::open(&android, ready.port)?;
    let lease = Lease::connect(
        forward.local,
        &request,
        &format!("{} (Android)", project.config.name),
    )?;
    let logs = if matches!(attach, Attach::Logs) {
        let mut pid = android.command();
        pid.args(["shell", "pidof", id]);
        let bytes = bounded_command(pid, None, 128)?;
        let pid: u32 = std::str::from_utf8(&bytes)?
            .trim()
            .parse()
            .context("Android app process unavailable")?;
        let mut logcat = android.command();
        logcat.arg("logcat").arg(format!("--pid={pid}"));
        Some(ChildGuard(logcat.spawn()?))
    } else {
        None
    };
    lease.wait(logs)
}

struct SimulatorRequest<'a> {
    root: &'a Path,
    request: &'a LaunchRequest,
}
impl Drop for SimulatorRequest<'_> {
    fn drop(&mut self) {
        // Only clean our own nonce, never a different launch.
        let remove = |name: &str, matches: &dyn Fn(&[u8]) -> bool| {
            let path = self.root.join(name);
            if let Ok(bytes) = read_file(&path)
                && matches(&bytes)
            {
                let _ = fs::remove_file(path);
            }
        };
        remove(LAUNCH_FILE, &|bytes| {
            serde_json::from_slice::<LaunchRequest>(bytes)
                .is_ok_and(|r| r.nonce == self.request.nonce)
        });
        remove(READY_FILE, &|bytes| {
            serde_json::from_slice::<Ready>(bytes).is_ok_and(|r| r.nonce == self.request.nonce)
        });
    }
}

fn read_file(path: &Path) -> std::io::Result<Vec<u8>> {
    let file = File::open(path)?;
    let mut bytes = Vec::new();
    file.take(MAX_RENDEZVOUS_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}

pub(crate) fn simulator(project: &Project, attach: &Attach, _guard: LaunchGuard) -> Result<()> {
    let id = project.config.ios_bundle_id();
    let mut container = Command::new("xcrun");
    container.args(["simctl", "get_app_container", "booted", &id, "data"]);
    let output = bounded_command(container, None, MAX_RENDEZVOUS_BYTES)?;
    let path = PathBuf::from(std::str::from_utf8(&output)?.trim());
    ensure!(
        path.is_absolute() && path.is_dir(),
        "simulator app data container unavailable"
    );
    let root = path.join("tmp");
    fs::create_dir_all(&root)?;
    let request = launch_request()?;
    let _cleanup = SimulatorRequest {
        root: &root,
        request: &request,
    };
    let mut marker = tempfile::NamedTempFile::new_in(&root)?;
    serde_json::to_writer(&mut marker, &request)?;
    marker.flush()?;
    marker.persist(root.join(LAUNCH_FILE))?;
    let mut launch = Command::new("xcrun");
    launch.args(["simctl", "launch", "--terminate-running-process"]);
    let logs = if matches!(attach, Attach::Logs) {
        launch.args(["--console-pty", "booted", &id]);
        Some(ChildGuard(launch.spawn()?))
    } else {
        launch.args(["booted", &id]);
        ios::launch_installed_app(&mut launch)?;
        None
    };
    let ready = wait_ready(&request, || read_file(&root.join(READY_FILE)).ok())?;
    Lease::connect(
        ready.port,
        &request,
        &format!("{} (iOS simulator)", project.config.name),
    )?
    .wait(logs)
}

// Scoped interruption allows exact adb forward cleanup on Ctrl-C and SIGTERM
// instead of leaving a persistent port in the adb server. Handlers only set
// a lock-free atomic; all process/file cleanup is normal CLI code.
#[cfg(unix)]
struct Interrupt {
    old_int: libc::sigaction,
    old_term: libc::sigaction,
}

#[cfg(unix)]
extern "C" fn interrupted(_signal: libc::c_int) {
    INTERRUPTED.store(true, Ordering::Relaxed);
}
#[cfg(unix)]
impl Interrupt {
    fn install() -> Result<Self> {
        INTERRUPTED.store(false, Ordering::Relaxed);
        // SAFETY: sigaction structs are initialized, the handler only sets
        // an atomic; restore the original handlers when this command ends.
        unsafe {
            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = interrupted as *const () as usize;
            libc::sigemptyset(&mut action.sa_mask);
            let mut old_int = std::mem::zeroed();
            let mut old_term = std::mem::zeroed();
            if libc::sigaction(libc::SIGINT, &action, &mut old_int) != 0 {
                return Err(std::io::Error::last_os_error().into());
            }
            if libc::sigaction(libc::SIGTERM, &action, &mut old_term) != 0 {
                libc::sigaction(libc::SIGINT, &old_int, std::ptr::null_mut());
                return Err(std::io::Error::last_os_error().into());
            }
            Ok(Self { old_int, old_term })
        }
    }
}
#[cfg(unix)]
impl Drop for Interrupt {
    fn drop(&mut self) {
        INTERRUPTED.store(false, Ordering::Relaxed);
        // SAFETY: restore the handlers captured by install on this process.
        unsafe {
            libc::sigaction(libc::SIGINT, &self.old_int, std::ptr::null_mut());
            libc::sigaction(libc::SIGTERM, &self.old_term, std::ptr::null_mut());
        }
    }
}
#[cfg(windows)]
struct Interrupt;
#[cfg(windows)]
unsafe extern "system" fn interrupted(event: u32) -> i32 {
    use windows_sys::Win32::System::Console::{CTRL_BREAK_EVENT, CTRL_C_EVENT};
    if matches!(event, CTRL_C_EVENT | CTRL_BREAK_EVENT) {
        INTERRUPTED.store(true, Ordering::Relaxed);
        1
    } else {
        0
    }
}
#[cfg(windows)]
impl Interrupt {
    fn install() -> Result<Self> {
        INTERRUPTED.store(false, Ordering::Relaxed);
        // SAFETY: process-local handler, only writes a static atomic.
        if unsafe {
            windows_sys::Win32::System::Console::SetConsoleCtrlHandler(Some(interrupted), 1)
        } == 0
        {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok(Self)
    }
}
#[cfg(windows)]
impl Drop for Interrupt {
    fn drop(&mut self) {
        INTERRUPTED.store(false, Ordering::Relaxed);
        // SAFETY: unregister precisely the callback installed above.
        unsafe {
            windows_sys::Win32::System::Console::SetConsoleCtrlHandler(Some(interrupted), 0);
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/mobile_devtools.rs"]
mod tests;
