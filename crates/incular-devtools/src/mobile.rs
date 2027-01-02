//! CLI-owned mobile debug sessions. The app never publishes a host discovery
//! record using its remote PID; only the CLI does that after its lease is live.

use crate::AgentHandle;
use incular_devtools_protocol::mobile::{
    LAUNCH_FILE, LaunchRequest, MAX_RENDEZVOUS_BYTES, READY_FILE, Ready,
};
use std::{
    fs::File,
    io::{self, Read, Write},
    net::TcpListener,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, SystemTime},
};

static HOST_PID: AtomicU32 = AtomicU32::new(0);

pub(crate) fn host_pid() -> Option<u32> {
    std::num::NonZeroU32::new(HOST_PID.load(Ordering::Acquire)).map(std::num::NonZeroU32::get)
}

// One process owns one mobile target; keep GetTargetInfo and the initial
// Hello response consistent even when called on different threads.
struct HostIdentity(u32);
impl HostIdentity {
    fn acquire(pid: u32) -> io::Result<Self> {
        HOST_PID
            .compare_exchange(0, pid, Ordering::AcqRel, Ordering::Acquire)
            .map(|_| Self(pid))
            .map_err(|_| io::Error::other("a mobile DevTools target is already active"))
    }
}
impl Drop for HostIdentity {
    fn drop(&mut self) {
        let _ = HOST_PID.compare_exchange(self.0, 0, Ordering::AcqRel, Ordering::Acquire);
    }
}

fn take_request(root: &Path) -> io::Result<Option<LaunchRequest>> {
    let path = root.join(LAUNCH_FILE);
    let metadata = match std::fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    if !metadata.is_file() {
        // Do not follow a symbolic link or open a special file.
        return Ok(None);
    }
    let file = match File::open(&path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    // Consume even malformed/expired requests: a later ordinary launch
    // cannot inadvertently retain permission to expose a debug listener.
    std::fs::remove_file(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file()
        || metadata.len() > MAX_RENDEZVOUS_BYTES as u64
        || !metadata
            .modified()
            .ok()
            .and_then(|modified| SystemTime::now().duration_since(modified).ok())
            .is_some_and(|age| age <= Duration::from_secs(120))
    {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    file.take(MAX_RENDEZVOUS_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    Ok((bytes.len() <= MAX_RENDEZVOUS_BYTES)
        .then(|| serde_json::from_slice::<LaunchRequest>(&bytes).ok())
        .flatten()
        .filter(LaunchRequest::valid))
}

/// Takes a private one-shot launch request and starts the same native target
/// transport, restricted to loopback and an authenticated CLI lifetime lease.
/// Returns None if this was not a requested development launch.
///
/// This never starts automatically in a release build, even if directly
/// invoked by an embedder outside the CLI.
pub fn spawn(
    root: &Path,
    runtime: impl FnOnce() -> incular_runtime::TokioHandle,
    wake: Arc<dyn Fn() + Send + Sync>,
) -> io::Result<Option<AgentHandle>> {
    if !cfg!(debug_assertions) {
        return Ok(None);
    }
    let Some(request) = take_request(root)? else {
        return Ok(None);
    };
    let identity = HostIdentity::acquire(request.host_pid)?;
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let port = listener.local_addr()?.port();
    // Readiness contains no credential and is atomically published.
    let mut ready = tempfile::NamedTempFile::new_in(root)?;
    serde_json::to_writer(
        &mut ready,
        &Ready {
            nonce: request.nonce,
            port,
        },
    )
    .map_err(io::Error::other)?;
    ready.flush()?;
    ready.persist(root.join(READY_FILE)).map_err(|e| e.error)?;
    let (agent, state, completion) = crate::prepare_agent(wake.clone());
    runtime().spawn(crate::app_diagnostics::without_trace_capture(async move {
        let completion = completion;
        crate::session::serve(listener, request.auth_token, state, true).await;
        drop(identity);
        drop(completion);
        // StopCompletion has now published the terminal state. Give the
        // main-thread shell a chance to drop its passive error/log hooks.
        wake();
    }));
    Ok(Some(agent))
}

#[cfg(test)]
#[path = "../tests/unit/mobile.rs"]
mod tests;
