//! Literal, bounded build-only environment overrides; never serialized into
//! Incular.toml, packaging metadata, or app assets.

use anyhow::{Context, Result, bail};
use clap::Args;
use sha2::{Digest as _, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt, fs,
    io::Read as _,
    path::{Path, PathBuf},
    process::Command,
};

const MAX_FILE_BYTES: u64 = 1024 * 1024;
const MAX_TOTAL_BYTES: usize = 1024 * 1024;
const MAX_KEYS: usize = 256;

/// Opt-in settings for an app's build, shared by platform commands.
#[derive(Clone, Default, Args)]
pub struct BuildOptions {
    /// Named [flavors.NAME] overlay in Incular.toml.
    #[arg(long, value_name = "NAME")]
    pub flavor: Option<String>,
    /// Override the resolved app build number (also in app_build_version!).
    #[arg(long, value_name = "NUMBER")]
    pub build_number: Option<u32>,
    /// Build process variable, as literal KEY=VALUE; repeatable.
    #[arg(long = "env", value_name = "KEY=VALUE")]
    pub env: Vec<String>,
    /// Read literal build process variables from FILE; repeatable.
    #[arg(long = "env-file", value_name = "FILE")]
    pub env_files: Vec<PathBuf>,
}

impl fmt::Debug for BuildOptions {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("BuildOptions")
            .field("flavor", &self.flavor)
            .field("build_number", &self.build_number)
            .field("env_count", &self.env.len())
            .field("env_file_count", &self.env_files.len())
            .finish()
    }
}

/// Explicitly supplied environment, with a redacted Debug implementation.
#[derive(Default)]
pub(super) struct BuildEnvironment {
    values: BTreeMap<String, (String, String)>,
    files: Vec<PathBuf>,
    // Detect an exact copy as well as symlinks/hard links, on every OS.
    fingerprints: Vec<(u64, [u8; 32])>,
}

impl fmt::Debug for BuildEnvironment {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("BuildEnvironment")
            .field("variable_count", &self.values.len())
            .field("file_count", &self.files.len())
            .finish()
    }
}

impl BuildEnvironment {
    /// File names are relative to the caller, not to a selected app.
    pub(super) fn load(options: &BuildOptions, dir: &Path) -> Result<Self> {
        let mut environment = Self::default();
        let mut total = 0;
        for path in &options.env_files {
            let canonical = fs::canonicalize(path)
                .with_context(|| format!("cannot open --env-file {}", path.display()))?;
            if environment.files.contains(&canonical) {
                bail!("the same --env-file was supplied twice");
            }
            // These are automatically copied in a build. Also compare the
            // lexical path before canonicalizing to reject a symlink there.
            let absolute = std::path::absolute(path)?;
            for name in ["assets", "platform"] {
                let root = dir.join(name);
                if absolute.starts_with(&root)
                    || fs::canonicalize(&root).is_ok_and(|root| canonical.starts_with(root))
                {
                    bail!("--env-file must be outside app assets and platform overlays");
                }
            }
            let metadata = fs::metadata(&canonical)?;
            if !metadata.is_file() || metadata.len() > MAX_FILE_BYTES {
                bail!("--env-file must be a regular UTF-8 file of at most 1 MiB");
            }
            let mut bytes = Vec::new();
            fs::File::open(&canonical)?
                .take(MAX_FILE_BYTES + 1)
                .read_to_end(&mut bytes)?;
            total += bytes.len();
            if total > MAX_TOTAL_BYTES {
                bail!("build environment exceeds 1 MiB");
            }
            let text = std::str::from_utf8(&bytes)
                .map_err(|_| anyhow::anyhow!("--env-file must be UTF-8"))?;
            for (line, text) in text.lines().enumerate() {
                if text.trim().is_empty() || text.trim_start().starts_with('#') {
                    continue;
                }
                let location = || format!("--env-file line {}", line + 1);
                let (key, value) = assignment(text, location)?;
                if environment
                    .values
                    .insert(key.to_ascii_uppercase(), (key.to_owned(), value.to_owned()))
                    .is_some()
                {
                    bail!("duplicate variable in --env-file input");
                }
                check_count(environment.values.len())?;
            }
            environment
                .fingerprints
                .push((bytes.len() as u64, Sha256::digest(&bytes).into()));
            environment.files.push(canonical);
        }
        let mut command_keys = BTreeSet::new();
        for (index, entry) in options.env.iter().enumerate() {
            total += entry.len();
            if total > MAX_TOTAL_BYTES {
                bail!("build environment exceeds 1 MiB");
            }
            let (key, value) = assignment(entry, || format!("--env entry {}", index + 1))?;
            // Environment-variable names are case-insensitive on Windows:
            // the same normalized name means an override on every host.
            if !command_keys.insert(key.to_ascii_uppercase()) {
                bail!("duplicate variable in --env input");
            }
            environment
                .values
                .insert(key.to_ascii_uppercase(), (key.to_owned(), value.to_owned()));
            check_count(environment.values.len())?;
        }
        Ok(environment)
    }

    pub(super) fn apply(&self, command: &mut Command) {
        command.envs(self.values.values().map(|(key, value)| (key, value)));
    }

    pub(super) fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    pub(super) fn files(&self) -> &[PathBuf] {
        &self.files
    }

    pub(super) fn reject_asset(&self, path: &Path) -> Result<()> {
        if self.files.is_empty() {
            return Ok(());
        }
        if let Ok(canonical) = fs::canonicalize(path) {
            let metadata = fs::metadata(&canonical)?;
            let alias = self.files.iter().any(|file| {
                file == &canonical
                    || (metadata.is_dir() && file.starts_with(&canonical))
                    || same_file(&metadata, file)
            });
            let copied = if metadata.is_file()
                && self
                    .fingerprints
                    .iter()
                    .any(|(size, _)| *size == metadata.len())
            {
                // Only files with a matching (bounded) byte length need a
                // read. Never log either file's contents.
                let mut bytes = Vec::new();
                fs::File::open(&canonical)?
                    .take(MAX_FILE_BYTES + 1)
                    .read_to_end(&mut bytes)?;
                let hash: [u8; 32] = Sha256::digest(&bytes).into();
                self.fingerprints.contains(&(bytes.len() as u64, hash))
            } else {
                false
            };
            if alias || copied {
                bail!(
                    "an explicitly supplied --env-file would be shipped as an app asset; move it outside the asset patterns and platform overlays"
                );
            }
        }
        Ok(())
    }

    /// Gradle may traverse symlinked resource directories. Check the links
    /// themselves (and their canonical paths) without following cycles.
    pub(super) fn reject_overlay(&self, directory: &Path) -> Result<()> {
        if self.files.is_empty() || !directory.exists() {
            return Ok(());
        }
        self.reject_asset(directory)?;
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            let path = entry.path();
            self.reject_asset(&path)?;
            let kind = entry.file_type()?;
            if kind.is_symlink() && path.is_dir() {
                bail!("--env-file cannot be combined with symlinked platform overlay directories");
            }
            if kind.is_dir() {
                self.reject_overlay(&path)?;
            }
        }
        Ok(())
    }
}

fn check_count(count: usize) -> Result<()> {
    if count > MAX_KEYS {
        bail!("build environment has more than {MAX_KEYS} variables");
    }
    Ok(())
}

/// No expansion, quoting, escapes, export statements, command substitution,
/// or logging of the source text. Values can include '=' and '#'.
fn assignment(text: &str, location: impl FnOnce() -> String) -> Result<(&str, &str)> {
    let Some((key, value)) = text.split_once('=') else {
        bail!("{}: expected literal KEY=VALUE", location());
    };
    let key = key.trim();
    let valid = !key.is_empty()
        && (key.as_bytes()[0].is_ascii_alphabetic() || key.as_bytes()[0] == b'_')
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        && !value.contains(['\0', '\n', '\r']);
    if !valid {
        bail!("{}: invalid environment name or value", location());
    }
    // Do not let an overlay override the CLI's own artifact or version
    // selection, compiler/loader controls, or the executable search path.
    let normalized = key.to_ascii_uppercase();
    let reserved = ["CARGO_", "RUST", "INCULAR_", "LD_", "DYLD_"]
        .iter()
        .any(|prefix| normalized.starts_with(prefix))
        || matches!(
            normalized.as_str(),
            "PATH" | "CARGO" | "CC" | "CXX" | "AR" | "HOME" | "USERPROFILE" | "SYSTEMROOT"
        );
    if reserved {
        bail!(
            "{}: reserved build-tool variable; use the CLI's explicit controls",
            location()
        );
    }
    Ok((key, value))
}

// A hard-linked Unix asset can name the exact same file with a different path.
#[cfg(unix)]
fn same_file(metadata: &fs::Metadata, file: &Path) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    fs::metadata(file)
        .is_ok_and(|other| metadata.dev() == other.dev() && metadata.ino() == other.ino())
}

#[cfg(not(unix))]
fn same_file(_metadata: &fs::Metadata, _file: &Path) -> bool {
    false
}
