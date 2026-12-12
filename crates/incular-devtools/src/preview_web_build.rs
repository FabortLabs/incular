//! Isolated Cargo compilation for a prepared widget-preview scaffold.

use std::{
    ffi::OsStr,
    fs, io,
    path::{Path, PathBuf},
    process::{Command, ExitStatus},
};

use serde_json::Value;

/// Selects whether the generated scaffold may reconcile its own lockfile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewLockPolicy {
    /// Build using the existing lockfile without changing it.
    Locked,
    /// Add local scaffold packages to the lockfile without updating the
    /// workspace's existing dependency versions.
    ReconcileWorkspace,
}

/// Whether generated preview Cargo commands can fetch missing dependencies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PreviewCargoNetworkPolicy {
    /// Require dependencies already in the Cargo cache.
    #[default]
    Offline,
    /// Allow Cargo to use the network, subject to the user's Cargo settings.
    Allow,
}

/// Why a host compilation could not produce the browser module.
#[derive(Debug, thiserror::Error)]
pub enum PreviewWebBuildError {
    /// The scaffold, cache, or Cargo command could not be accessed.
    #[error("preview build I/O: {0}")]
    Io(#[from] io::Error),
    /// Cargo failed before it produced a usable artifact.
    #[error("preview Cargo {operation} failed ({status}): {diagnostics}")]
    Cargo {
        /// Cargo subcommand that failed.
        operation: &'static str,
        /// Process exit status.
        status: ExitStatus,
        /// Rendered Cargo and compiler diagnostics.
        diagnostics: String,
    },
    /// The scaffold manifest is not valid TOML.
    #[error("invalid preview Cargo.toml: {0}")]
    InvalidManifest(#[from] toml::de::Error),
    /// The scaffold is not the root of its own Cargo workspace.
    #[error("the preview scaffold must declare its own Cargo workspace")]
    SeparateWorkspace,
    /// Cargo returned invalid artifact metadata.
    #[error("invalid preview Cargo build output: {0}")]
    InvalidOutput(#[from] serde_json::Error),
    /// The selected scaffold did not produce exactly one usable browser module.
    #[error("preview Cargo build must report one scaffold cdylib WASM artifact inside the cache")]
    Artifact,
}

/// The browser module reported by Cargo and the lockfile used to compile it.
#[derive(Debug)]
pub struct CompiledPreviewWebHost {
    wasm: PathBuf,
    lock: PathBuf,
}

impl CompiledPreviewWebHost {
    /// The compiled WASM module to hand to the browser packager.
    #[must_use]
    pub fn wasm_path(&self) -> &Path {
        &self.wasm
    }

    /// The scaffold's Cargo.lock to hand to the browser packager.
    #[must_use]
    pub fn lock_path(&self) -> &Path {
        &self.lock
    }

    /// Builds only the generated host library for the browser, offline and
    /// with one build job. The caller provides the scaffold directory, a
    /// separate absolute Cargo target directory, and the Cargo executable.
    ///
    /// Only the generated scaffold lockfile can be reconciled. On success,
    /// Cargo's artifact metadata identifies the compiled module even when
    /// the library name is not the package name.
    ///
    /// # Errors
    /// Returns an error for invalid paths, an unresolved dependency, compiler
    /// failure, or missing/ambiguous output.
    pub fn build(
        scaffold: &Path,
        target_dir: &Path,
        cargo: &OsStr,
        lock_policy: PreviewLockPolicy,
    ) -> Result<Self, PreviewWebBuildError> {
        PreviewWebBuildPlan::resolve(
            scaffold,
            target_dir,
            cargo,
            lock_policy,
            PreviewCargoNetworkPolicy::Offline,
        )?
        .compile()
    }
}

/// A validated scaffold with the same lockfile that Cargo will use
/// with `--locked`. Web hosts can check their binding version before compiling.
pub(crate) struct PreviewWebBuildPlan<'a> {
    cargo: &'a OsStr,
    scaffold: PathBuf,
    manifest: PathBuf,
    target_dir: PathBuf,
    lock: PathBuf,
    network_policy: PreviewCargoNetworkPolicy,
}

impl<'a> PreviewWebBuildPlan<'a> {
    pub(crate) fn resolve(
        scaffold: &Path,
        target_dir: &Path,
        cargo: &'a OsStr,
        lock_policy: PreviewLockPolicy,
        network_policy: PreviewCargoNetworkPolicy,
    ) -> Result<Self, PreviewWebBuildError> {
        if !target_dir.is_absolute() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "preview cache path must be absolute",
            )
            .into());
        }
        let scaffold = scaffold.canonicalize()?;
        let manifest = scaffold.join("Cargo.toml");
        if !fs::symlink_metadata(&manifest)?.file_type().is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "preview Cargo.toml must be a regular file",
            )
            .into());
        }
        let layout: toml::Value = toml::from_str(&fs::read_to_string(&manifest)?)?;
        if !layout.get("workspace").is_some_and(toml::Value::is_table)
            || layout
                .get("package")
                .and_then(|package| package.get("workspace"))
                .is_some()
        {
            return Err(PreviewWebBuildError::SeparateWorkspace);
        }
        let lock = scaffold.join("Cargo.lock");
        match fs::symlink_metadata(&lock) {
            Ok(info) if info.file_type().is_file() => {}
            Err(error)
                if error.kind() == io::ErrorKind::NotFound
                    && lock_policy == PreviewLockPolicy::ReconcileWorkspace => {}
            Err(error) => return Err(error.into()),
            Ok(_) => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "preview Cargo.lock must be a regular file",
                )
                .into());
            }
        }
        fs::create_dir_all(target_dir)?;
        let target_dir = target_dir.canonicalize()?;
        let plan = Self {
            cargo,
            scaffold,
            manifest,
            target_dir,
            lock,
            network_policy,
        };
        if lock_policy == PreviewLockPolicy::ReconcileWorkspace {
            let output = plan.command("update").arg("--workspace").output()?;
            if !output.status.success() {
                return Err(cargo_failure("update", output.status, &output.stderr, &[]));
            }
        }
        Ok(plan)
    }

    #[cfg(feature = "preview-discovery")]
    pub(crate) fn lock_path(&self) -> &Path {
        &self.lock
    }

    fn command(&self, operation: &str) -> Command {
        let mut command = Command::new(self.cargo);
        command.current_dir(&self.scaffold).arg(operation);
        if self.network_policy == PreviewCargoNetworkPolicy::Offline {
            command.arg("--offline");
        }
        command
            .arg("--manifest-path")
            .arg(&self.manifest)
            .env("CARGO_TARGET_DIR", &self.target_dir)
            .env("CARGO_PROFILE_DEV_DEBUG", "0");
        command
    }

    pub(crate) fn compile(self) -> Result<CompiledPreviewWebHost, PreviewWebBuildError> {
        let output = self
            .command("build")
            .args([
                "--locked",
                "--jobs",
                "1",
                "--lib",
                "--target",
                "wasm32-unknown-unknown",
                "--message-format=json",
            ])
            .output()?;
        if !output.status.success() {
            return Err(cargo_failure(
                "build",
                output.status,
                &output.stderr,
                &output.stdout,
            ));
        }
        let wasm = selected_artifact(&output.stdout, &self.manifest, &self.target_dir)?;
        Ok(CompiledPreviewWebHost {
            wasm,
            lock: self.lock,
        })
    }
}

fn messages(stdout: &[u8]) -> impl Iterator<Item = Result<Value, serde_json::Error>> + '_ {
    stdout
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
        .map(serde_json::from_slice)
}

fn cargo_failure(
    operation: &'static str,
    status: ExitStatus,
    stderr: &[u8],
    stdout: &[u8],
) -> PreviewWebBuildError {
    let mut diagnostics = String::from_utf8_lossy(stderr).into_owned();
    for message in messages(stdout).filter_map(Result::ok) {
        if let Some(rendered) = message["message"]["rendered"].as_str() {
            diagnostics.push_str(rendered);
        }
    }
    PreviewWebBuildError::Cargo {
        operation,
        status,
        diagnostics,
    }
}

fn selected_artifact(
    stdout: &[u8],
    manifest: &Path,
    cache: &Path,
) -> Result<PathBuf, PreviewWebBuildError> {
    let mut artifact = None;
    for message in messages(stdout) {
        let message = message?;
        if message["reason"] != "compiler-artifact"
            || message["manifest_path"].as_str().map(Path::new) != Some(manifest)
            || !message["target"]["crate_types"]
                .as_array()
                .is_some_and(|types| types.iter().any(|ty| ty == "cdylib"))
        {
            continue;
        }
        for filename in message["filenames"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            let path = Path::new(filename);
            if path.extension() != Some(OsStr::new("wasm")) {
                continue;
            }
            if artifact.is_some()
                || !path.is_absolute()
                || !fs::symlink_metadata(path)?.file_type().is_file()
            {
                return Err(PreviewWebBuildError::Artifact);
            }
            let path = path.canonicalize()?;
            if !path.starts_with(cache.join("wasm32-unknown-unknown")) {
                return Err(PreviewWebBuildError::Artifact);
            }
            artifact = Some(path);
        }
    }
    artifact.ok_or(PreviewWebBuildError::Artifact)
}
