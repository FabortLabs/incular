//! `[updates]` in `Incular.toml`: where a packaged app looks for new versions
//! of itself, and the keys it believes.

use crate::registry::source::is_this_computer;
use anyhow::{Result, bail};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use incular_package::UpdateSource;
use serde::Deserialize;

/// `[updates]`.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Updates {
    /// The `https` address of the signed list of releases.
    pub url: String,
    /// Ed25519 public keys, in base64. A release signed with any of them is
    /// taken, so that a new key can come before the old one goes.
    pub public_keys: Vec<String>,
}

impl Updates {
    /// What the package tells the app.
    #[must_use]
    pub fn source(&self) -> UpdateSource {
        UpdateSource {
            url: self.url.clone(),
            public_keys: self.public_keys.clone(),
        }
    }

    pub(crate) fn validate(&self) -> Result<()> {
        let host = match self.url.split_once("://") {
            Some(("https", host)) => host,
            // For trying the updater out.
            Some(("http", host)) if is_this_computer(host) => host,
            _ => "",
        };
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
