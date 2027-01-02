//! Resolve a selected build flavor before the ordinary config validation.

use super::RawConfig;
use anyhow::{Context, Result, bail};
use toml::{Table, Value};

/// Names are path components, not arbitrary directory paths. Restrict the
/// alphabet on every OS, including case-insensitive filesystems.
pub fn validate_name(name: &str) -> Result<()> {
    let reserved = matches!(name, "con" | "prn" | "aux" | "nul")
        || ["com", "lpt"].iter().any(|prefix| {
            name.strip_prefix(prefix).is_some_and(|digit| {
                matches!(
                    digit,
                    "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9"
                )
            })
        });
    if name.is_empty()
        || name.len() > 48
        || !name.as_bytes()[0].is_ascii_lowercase()
        || !name.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'-'
        })
        || reserved
    {
        bail!(
            "flavor names must be 1–48 lowercase letters, digits, underscores or hyphens, begin with a letter and not be a reserved device name"
        );
    }
    Ok(())
}

/// Tables merge recursively; a scalar or array is a complete replacement.
/// The ordinary typed configuration still reports unknown or mistyped keys.
fn merge(base: &mut Table, overlay: Table) {
    for (key, value) in overlay {
        match (base.get_mut(&key), value) {
            (Some(Value::Table(existing)), Value::Table(overlay)) => merge(existing, overlay),
            (_, value) => {
                base.insert(key, value);
            }
        }
    }
}

pub(super) fn parse(text: &str, flavor: Option<&str>) -> Result<RawConfig> {
    // The common, non-flavored path still decodes the typed config once.
    // On a parse error inspect the table for overlays, otherwise preserve
    // the ordinary parser's span diagnostics.
    if flavor.is_none()
        && let Ok(raw) = toml::from_str(text)
    {
        return Ok(raw);
    }
    let mut base: Table = toml::from_str(text)?;
    let Some(flavors) = base.remove("flavors") else {
        if let Some(flavor) = flavor {
            validate_name(flavor)?;
            bail!("unknown flavor {flavor:?}; no [flavors] in Incular.toml");
        }
        return Ok(toml::from_str(text)?);
    };
    let Value::Table(flavors) = flavors else {
        bail!("[flavors] must be a table of named configuration overlays");
    };
    let default: RawConfig = Value::Table(base.clone())
        .try_into()
        .context("in base config")?;
    let mut selected = None;
    for (name, overlay) in flavors {
        validate_name(&name)?;
        let Value::Table(overlay) = overlay else {
            bail!("flavors.{name} must be a table");
        };
        if overlay.contains_key("flavors") {
            bail!("flavors.{name} cannot contain nested flavors");
        }
        let mut merged = base.clone();
        merge(&mut merged, overlay);
        let raw: RawConfig = Value::Table(merged)
            .try_into()
            .with_context(|| format!("in flavors.{name}"))?;
        if flavor == Some(name.as_str()) {
            selected = Some(raw);
        }
    }
    match flavor {
        None => Ok(default),
        Some(name) => {
            validate_name(name)?;
            selected.with_context(|| format!("unknown flavor {name:?}"))
        }
    }
}
