//! `[updates]` in `Incular.toml`: where a packaged app looks for new versions
//! of itself, and the keys it believes.

use anyhow::{Result, bail};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use serde::{Deserialize, Serialize};

/// `[updates]`.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Updates {
    /// The `https` address of the signed list of releases.
    pub url: String,
    /// Ed25519 public keys, in base64. A release signed with any of them is
    /// taken, so that a new key can come before the old one goes.
    pub public_keys: Vec<String>,
}

impl Updates {
    pub(crate) fn validate(&self) -> Result<()> {
        let host = self.url.strip_prefix("https://").unwrap_or_default();
        if host.is_empty()
            || host.starts_with('/')
            || self
                .url
                .contains(|character: char| character.is_whitespace() || character.is_control())
        {
            bail!(
                "updates.url: {:?} is not an address like \"https://example.com/updates.json\"",
                self.url
            );
        }
        if self.public_keys.is_empty() {
            bail!("updates.public-keys needs at least one key, or no update could be trusted");
        }
        if let Some(key) = self
            .public_keys
            .iter()
            .find(|key| !BASE64.decode(key).is_ok_and(|bytes| bytes.len() == 32))
        {
            bail!("updates.public-keys: {key:?} is not an Ed25519 public key in base64");
        }
        Ok(())
    }
}
