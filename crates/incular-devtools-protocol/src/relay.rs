//! Local development relay envelope. The bytes after the five-byte header
//! are the original DevTools text frame, not a second JSON protocol.

use serde::{Deserialize, Serialize};

/// WebSocket subprotocol selected by the browser development relay.
pub const SUBPROTOCOL: &str = "incular-devtools-relay-v1";
/// A browser page obtains its per-run credentials from this same-origin POST.
pub const BOOTSTRAP_PATH: &str = "/.incular/devtools";
/// Upgrade path only for the browser-side relay.
pub const PAGE_PATH: &str = "/.incular/devtools/page";
/// Bound on simultaneous virtual connections, including handshakes.
pub const MAX_CLIENTS: usize = 8;
/// The existing target-side text message limit.
pub const MAX_REQUEST_BYTES: usize = 64 * 1024;
/// The response budget plus the small protocol envelope.
pub const MAX_RESPONSE_BYTES: usize = 33 * 1024 * 1024;
/// Number of bytes preceding each relay frame's text.
pub const HEADER_BYTES: usize = 5;

/// Credentials are deliberately not Debug: do not print or put them in URLs.
#[derive(Clone, Serialize, Deserialize)]
pub struct Bootstrap {
    pub pid: u32,
    pub app_name: String,
    pub port: u16,
    pub relay_token: String,
    pub auth_token: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Kind {
    Open = 1,
    Text = 2,
    Close = 3,
}

/// Borrowed validated relay frame. Unknown identifiers and over-budget
/// messages are rejected before creating any virtual connection.
pub struct Frame<'a> {
    pub kind: Kind,
    pub client: u32,
    pub text: &'a str,
}

impl Frame<'_> {
    #[must_use]
    pub fn decode(bytes: &[u8], max_text: usize) -> Option<Frame<'_>> {
        let (&tag, rest) = bytes.split_first()?;
        let (id, text) = rest.split_at_checked(4)?;
        let client = u32::from_be_bytes(id.try_into().ok()?);
        if client == 0 || text.len() > max_text {
            return None;
        }
        let kind = match tag {
            1 if text.is_empty() => Kind::Open,
            2 => Kind::Text,
            3 if text.is_empty() => Kind::Close,
            _ => return None,
        };
        Some(Frame {
            kind,
            client,
            text: std::str::from_utf8(text).ok()?,
        })
    }

    #[must_use]
    pub fn encode(kind: Kind, client: u32, text: &str) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(HEADER_BYTES + text.len());
        bytes.push(kind as u8);
        bytes.extend_from_slice(&client.to_be_bytes());
        bytes.extend_from_slice(text.as_bytes());
        bytes
    }
}
