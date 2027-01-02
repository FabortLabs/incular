//! Per-user DevTools session discovery. The desktop agent and browser
//! relay share the same atomic, private registration lease.

use incular_devtools_protocol::DiscoveryRecord;
pub use incular_devtools_protocol::local_discovery::{
    DiscoveryFileEntry, DiscoveryRegistration, register_session,
};
use incular_devtools_protocol::local_discovery::{MAX_DISCOVERY_RECORD_BYTES, sessions_dir};
use std::path::PathBuf;

const MAX_DISCOVERY_RECORDS: usize = 128;

/// Lists readable discovery records. Records whose process is provably gone
/// are skipped and best-effort deleted; where liveness cannot be determined the
/// record is kept.
pub fn list_sessions() -> Vec<(DiscoveryRecord, PathBuf)> {
    let mut out = Vec::new();
    let Some(dir) = sessions_dir() else {
        return out;
    };
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return out;
    };
    for entry in entries.flatten().take(MAX_DISCOVERY_RECORDS) {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        if metadata.len() > MAX_DISCOVERY_RECORD_BYTES {
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let Ok(record) = serde_json::from_slice::<DiscoveryRecord>(&bytes) else {
            continue;
        };
        match process_liveness(record.pid) {
            Some(true) | None => out.push((record, path)),
            Some(false) => {
                let _ = std::fs::remove_file(&path);
            }
        }
    }
    out.sort_by_key(|(record, _)| record.started_unix_ms);
    out
}

#[cfg(target_os = "linux")]
fn process_liveness(pid: u32) -> Option<bool> {
    Some(std::path::Path::new(&format!("/proc/{pid}")).exists())
}

/// Windows: opens the process with the least privilege that can query its
/// exit status. A missing pid is dead; access denial still proves it exists.
#[cfg(windows)]
fn process_liveness(pid: u32) -> Option<bool> {
    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, GetLastError};
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    const STILL_ACTIVE: u32 = 259;
    // SAFETY: OpenProcess has no preconditions; the returned handle is closed
    // below on every path that obtained one.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle == 0 {
            return if GetLastError() == ERROR_ACCESS_DENIED {
                Some(true)
            } else {
                // ERROR_INVALID_PARAMETER: no process has this id.
                Some(false)
            };
        }
        let mut code = 0u32;
        let known = GetExitCodeProcess(handle, &mut code) != 0;
        CloseHandle(handle);
        known.then_some(code == STILL_ACTIVE)
    }
}

/// Other platforms have no dependency-free liveness probe; treat as alive.
#[cfg(not(any(target_os = "linux", windows)))]
fn process_liveness(_pid: u32) -> Option<bool> {
    None
}
