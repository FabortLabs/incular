//! Private launch rendezvous and lifetime handshake for mobile debug targets.
//! These are not application commands or public discovery records.

use serde::{Deserialize, Serialize};

/// One-shot request in the app's private files directory.
pub const LAUNCH_FILE: &str = ".incular-devtools-launch.json";
/// Non-secret readiness response, scoped by the request's random nonce.
pub const READY_FILE: &str = ".incular-devtools-ready.json";
/// Bound on both local rendezvous messages.
pub const MAX_RENDEZVOUS_BYTES: usize = 4096;
/// A new app must establish its CLI lease promptly.
pub const LEASE_TIMEOUT_SECS: u64 = 30;
/// Separate first-frame discriminator (never accepted by ordinary desktop targets).
pub const LEASE_VERSION: u32 = 1;
/// The app accepted the authenticated CLI lifetime connection.
pub const LEASE_ACCEPTED: &str = "incular-mobile-lease-v1";

/// Credentials are deliberately not Debug. Only the private launch channel
/// carries the token; the ready response carries no authentication secret.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LaunchRequest {
    /// Local CLI discovery identity; never the phone process ID.
    pub host_pid: u32,
    pub nonce: String,
    pub auth_token: String,
}

impl LaunchRequest {
    #[must_use]
    pub fn valid(&self) -> bool {
        let hex =
            |value: &str| value.len() == 32 && value.bytes().all(|byte| byte.is_ascii_hexdigit());
        self.host_pid != 0
            && hex(&self.nonce)
            && hex(&self.auth_token)
            && self.nonce != self.auth_token
    }
}

/// The app's actual OS-assigned loopback port, not a guessed device port.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ready {
    pub nonce: String,
    pub port: u16,
}

impl Ready {
    #[must_use]
    pub fn matches(&self, request: &LaunchRequest) -> bool {
        self.port != 0 && self.nonce == request.nonce && request.valid()
    }
}

/// One authenticated WebSocket held open by the CLI, independent of the
/// inspect client's Hello. Its closure revokes the debug transport.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LeaseHello {
    pub mobile_lease: u32,
    pub auth_token: String,
}

impl LeaseHello {
    #[must_use]
    pub fn matches(&self, token: &str) -> bool {
        self.mobile_lease == LEASE_VERSION && super::token_eq(&self.auth_token, token)
    }
}
