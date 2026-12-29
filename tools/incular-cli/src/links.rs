//! `[links]` in `Incular.toml`: the addresses that open the app.

use crate::config::is_word;
use anyhow::{Result, bail};
use serde::Deserialize;

/// Schemes that belong to browsers and the system.
const RESERVED: [&str; 10] = [
    "about",
    "blob",
    "content",
    "data",
    "file",
    "http",
    "https",
    "intent",
    "javascript",
    "mailto",
];

/// `[links]`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Links {
    /// Schemes of the app's own: `notes` for `notes://today`.
    pub schemes: Vec<String>,
    /// Hosts whose `https` addresses open the app on Android and iOS, once
    /// the site confirms it. `*.example.com` means every subdomain.
    pub domains: Vec<String>,
}

impl Links {
    pub(crate) fn validate(&self) -> Result<()> {
        for scheme in &self.schemes {
            // Android compares schemes with their case, and browsers send
            // them in lowercase.
            let valid = scheme.starts_with(|first: char| first.is_ascii_lowercase())
                && is_word(scheme, "+-.")
                && !scheme.contains(|character: char| character.is_ascii_uppercase());
            if !valid {
                bail!(
                    "links.schemes: {scheme:?} is not a scheme like \"notes\": use a lowercase \
                     letter, then lowercase letters, digits, +, - and ., without \"://\""
                );
            }
            if RESERVED.contains(&scheme.as_str()) {
                bail!(
                    "links.schemes: {scheme:?} belongs to the system; for web addresses, name \
                     the site in links.domains"
                );
            }
        }
        for domain in &self.domains {
            let host = domain.strip_prefix("*.").unwrap_or(domain);
            let valid = host.contains('.')
                && host.split('.').all(|label| is_word(label, "-"))
                && !host.contains(|character: char| character.is_ascii_uppercase());
            if !valid {
                bail!(
                    "links.domains: {domain:?} is not a host like \"example.com\" or \
                     \"*.example.com\"; leave out the scheme, port and path, and use lowercase"
                );
            }
        }
        for (key, values) in [("schemes", &self.schemes), ("domains", &self.domains)] {
            if let Some((_, value)) = values
                .iter()
                .enumerate()
                .find(|(index, value)| values[..*index].contains(value))
            {
                bail!("links.{key}: {value:?} is listed twice");
            }
        }
        Ok(())
    }
}
