//! What an app asks of the system, or of a fake.

use crate::{Secrets, platform_error};
use incular_platform::device::{DeviceError, DeviceReply};
use std::fmt;

/// What an application asks of the system, or of a [`fake`](crate::fake).
/// Printing it never shows the value.
#[non_exhaustive]
pub enum SecretRequest {
    Get {
        store: Secrets,
        key: String,
        reply: SecretReply,
    },
    Set {
        store: Secrets,
        key: String,
        value: Vec<u8>,
        reply: DeviceReply<()>,
    },
    Remove {
        store: Secrets,
        key: String,
        reply: DeviceReply<()>,
    },
    Clear {
        store: Secrets,
        reply: DeviceReply<()>,
    },
}

impl SecretRequest {
    pub fn fail(self, error: DeviceError) {
        match self {
            Self::Get { reply, .. } => reply.send(Err(error)),
            Self::Set { reply, .. } | Self::Remove { reply, .. } | Self::Clear { reply, .. } => {
                reply.send(Err(error));
            }
        }
    }
}

impl fmt::Debug for SecretRequest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (kind, store, key) = match self {
            Self::Get { store, key, .. } => ("Get", store, Some(key)),
            Self::Set { store, key, .. } => ("Set", store, Some(key)),
            Self::Remove { store, key, .. } => ("Remove", store, Some(key)),
            Self::Clear { store, .. } => ("Clear", store, None),
        };
        let mut request = formatter.debug_struct(kind);
        request.field("store", store);
        if let Some(key) = key {
            request.field("key", key);
        }
        request.finish_non_exhaustive()
    }
}

/// Where the value of a secret goes, `None` if there is none.
pub struct SecretReply(Reply);

enum Reply {
    Text(DeviceReply<Option<String>>),
    Bytes(DeviceReply<Option<Vec<u8>>>),
}

impl SecretReply {
    pub(crate) const fn text(reply: DeviceReply<Option<String>>) -> Self {
        Self(Reply::Text(reply))
    }

    pub(crate) const fn bytes(reply: DeviceReply<Option<Vec<u8>>>) -> Self {
        Self(Reply::Bytes(reply))
    }

    pub fn send(self, value: Result<Option<Vec<u8>>, DeviceError>) {
        match self.0 {
            Reply::Bytes(reply) => reply.send(value),
            Reply::Text(reply) => reply.send(value.and_then(|value| {
                value
                    .map(String::from_utf8)
                    .transpose()
                    .map_err(|_| platform_error(0, "the secret is not text; read it as bytes"))
            })),
        }
    }
}

impl fmt::Debug for SecretReply {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SecretReply")
    }
}
