//! Explicit installation and version-pinned launch of app-local developer
//! tools. Never uses an arbitrary PATH binary or installs on ordinary launch.

use crate::{
    cli::{DevtoolsArgs, PreviewArgs, ToolSelection},
    process,
    project::{ToolProject, cargo_program},
};
use anyhow::{Context, Result, bail};
use sha2::{Digest as _, Sha256};
use std::{
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Clone, Copy)]
enum Kind {
    Devtools,
    Preview,
}

impl Kind {
    fn package(self) -> &'static str {
        match self {
            Self::Devtools => "incular-devtools-ui",
            Self::Preview => "incular-devtools",
        }
    }

    fn binary(self) -> &'static str {
        match self {
            Self::Devtools => "incular-devtools",
            Self::Preview => "incular-preview",
        }
    }

    fn command(self) -> &'static str {
        match self {
            Self::Devtools => "devtools",
            Self::Preview => "preview",
        }
    }

    fn path(self) -> &'static str {
        match self {
            Self::Devtools => "tools/incular-devtools",
            Self::Preview => "crates/incular-devtools",
        }
    }
}

struct Plan {
    sdk: ToolProject,
    kind: Kind,
    // None means the official registry package, not a guessed Git fork.
    local: Option<PathBuf>,
    root: PathBuf,
}

impl Plan {
    fn find(kind: Kind, which: &ToolSelection) -> Result<Self> {
        let sdk = ToolProject::find(&which.selection())?;
        let (local, key) = match sdk.source.as_deref() {
            Some(
                "registry+https://github.com/rust-lang/crates.io-index"
                | "registry+https://index.crates.io/"
                | "sparse+https://index.crates.io/",
            ) => (None, "registry".to_owned()),
            // A local path or a resolved Git checkout can use its own tools,
            // but only when the complete same checkout contains them.
            source if source.is_none_or(|s| s.starts_with("git+")) => {
                let manifest = std::fs::canonicalize(&sdk.sdk_manifest)?;
                let crate_dir = manifest.parent().context("SDK manifest has no directory")?;
                let crates = crate_dir
                    .parent()
                    .context("local SDK has no crates directory")?;
                let workspace = crates.parent().context("local SDK has no workspace")?;
                if crate_dir.file_name().is_none_or(|name| name != "incular")
                    || crates.file_name().is_none_or(|name| name != "crates")
                {
                    bail!(
                        "local SDK tools require the full Incular checkout with crates/incular and {}",
                        kind.path()
                    );
                }
                let local = std::fs::canonicalize(workspace.join(kind.path()))
                    .with_context(|| format!("local SDK checkout lacks {}", kind.path()))?;
                // A symlink cannot silently select a tool in an unrelated checkout.
                let companion_manifest = std::fs::canonicalize(local.join("Cargo.toml"))
                    .context("local companion tool manifest is missing")?;
                if !local.starts_with(workspace)
                    || companion_manifest.parent() != Some(local.as_path())
                    || !companion_manifest.is_file()
                {
                    bail!("local companion tool is not in the selected SDK checkout");
                }
                let path = workspace
                    .to_str()
                    .context("SDK checkout path is not UTF-8")?;
                let mut hash = Sha256::new();
                hash.update(path.as_bytes());
                if let Some(source) = source {
                    hash.update(b"\0");
                    hash.update(source.as_bytes());
                }
                let key = hash
                    .finalize()
                    .iter()
                    .map(|byte| format!("{byte:02x}"))
                    .collect::<String>();
                (Some(local), format!("source-{key}"))
            }
            _ => bail!(
                "the selected SDK source is not crates.io or a complete local checkout; no matching companion install source"
            ),
        };
        let root = sdk
            .target_dir
            .join("incular-tools")
            .join(sdk.sdk_version.to_string())
            .join(key);
        Ok(Self {
            sdk,
            kind,
            local,
            root,
        })
    }

    fn binary(&self) -> PathBuf {
        self.root.join("bin").join(format!(
            "{}{}",
            self.kind.binary(),
            std::env::consts::EXE_SUFFIX
        ))
    }

    // An explicit --install must not be redirected into an unrelated Cargo
    // root through symlinks in a pre-existing managed cache. Respect the
    // app's configured target directory itself, but not aliases beneath it.
    fn check_cache(&self) -> Result<()> {
        let relative = self
            .root
            .strip_prefix(&self.sdk.target_dir)
            .context("tool cache is outside the target directory")?;
        let mut current = self.sdk.target_dir.clone();
        for part in relative.join("bin").components() {
            current.push(part.as_os_str());
            match std::fs::symlink_metadata(&current) {
                Ok(metadata) if !metadata.file_type().is_dir() => {
                    bail!("managed tool cache must contain real directories, not links or files");
                }
                Ok(_) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error).context("cannot inspect managed tool cache"),
            }
        }
        Ok(())
    }

    fn install(&self, which: &ToolSelection) -> Result<()> {
        self.check_cache()?;
        for path in [
            self.binary(),
            self.root.join(".crates.toml"),
            self.root.join(".crates2.json"),
        ] {
            match std::fs::symlink_metadata(path) {
                Ok(metadata) if !metadata.file_type().is_file() => {
                    bail!("managed companion and install metadata must be regular files")
                }
                Ok(_) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error).context("cannot inspect managed install files"),
            }
        }
        let mut command = Command::new(cargo_program());
        command
            .arg("install")
            .arg("--locked")
            .args(["--jobs", "1", "--force"])
            .arg("--root")
            .arg(&self.root)
            .arg("--bin")
            .arg(self.kind.binary());
        if let Some(local) = &self.local {
            ToolProject::verify_local_tool(
                &local.join("Cargo.toml"),
                self.kind.package(),
                self.kind.binary(),
                &self.sdk.sdk_version,
            )?;
            command.arg("--path").arg(local).current_dir(local);
        } else {
            // Only the known published companion at exactly the resolved
            // version. This path is used only by an explicit --install.
            command
                .arg(self.kind.package())
                .arg("--registry")
                .arg("crates-io")
                .arg("--version")
                .arg(format!("={}", self.sdk.sdk_version));
        }
        if matches!(self.kind, Kind::Preview) {
            command.args(["--features", "preview-discovery,preview-watch"]);
        }
        if which.cargo.offline || which.cargo.frozen {
            command.arg("--offline");
        }
        process::run_aside(&mut command)
            .with_context(|| format!("installing {} {}; the matching release must be published or use its complete local checkout", self.kind.package(), self.sdk.sdk_version))?;
        self.check_version()?;
        println!("{}", self.binary().display());
        Ok(())
    }

    fn check_version(&self) -> Result<()> {
        self.check_cache()?;
        let binary = self.binary();
        let hint = || {
            format!(
                "run cargo incular {} --install for this same project",
                self.kind.command()
            )
        };
        match std::fs::symlink_metadata(&binary) {
            Ok(metadata) if metadata.file_type().is_file() => {}
            Ok(_) => bail!(
                "managed companion executable must be a regular file; {}",
                hint()
            ),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => bail!(
                "{} {} is not installed in the managed tool cache; {}",
                self.kind.binary(),
                self.sdk.sdk_version,
                hint()
            ),
            Err(error) => return Err(error).context("cannot inspect managed companion executable"),
        }
        let output = Command::new(&binary)
            .arg("--version")
            .output()
            .with_context(|| format!("cannot check installed tool version; {}", hint()))?;
        let expected = format!("{} {}", self.kind.binary(), self.sdk.sdk_version);
        // Do not print arbitrary output from a mismatched program.
        if !output.status.success()
            || output.stdout.len() > 128
            || std::str::from_utf8(&output.stdout).ok().map(str::trim) != Some(expected.as_str())
        {
            bail!(
                "installed tool version does not match {expected}; {}",
                hint()
            );
        }
        Ok(())
    }

    fn launch(&self) -> Result<Command> {
        self.check_version()?;
        let mut command = Command::new(self.binary());
        // Explicit project path selection for preview; do not import
        // --env, flavor or build-number inputs into a developer tool.
        command.current_dir(&self.sdk.dir);
        Ok(command)
    }

    /// The existing preview binary's default host manifest pins the registry
    /// SDK version. For a local SDK explicitly use that same checkout instead.
    fn preview_manifest(&self) -> Result<Option<PathBuf>> {
        if self.local.is_none() {
            return Ok(None);
        }
        let manifest = std::fs::canonicalize(&self.sdk.sdk_manifest)?;
        let sdk = manifest.parent().context("SDK manifest has no directory")?;
        let path = sdk.to_str().context("SDK path is not UTF-8")?;
        let mut host: toml::Table = toml::from_str(
            "[package]\nname = 'incular-preview-host'\nversion = '0.0.0'\nedition = '2024'\n[workspace]\nresolver = '3'\n[lib]\ncrate-type = ['cdylib']\n[dependencies]\nwasm-bindgen = '0.2'\n[dependencies.incular]\ndefault-features = false\nfeatures = ['webgpu']\n",
        )?;
        let dependency = host
            .get_mut("dependencies")
            .and_then(toml::Value::as_table_mut)
            .and_then(|table| table.get_mut("incular"))
            .and_then(toml::Value::as_table_mut)
            .context("invalid preview host template")?;
        dependency.insert("path".to_owned(), toml::Value::String(path.to_owned()));
        dependency.insert(
            "version".to_owned(),
            toml::Value::String(format!("={}", self.sdk.sdk_version)),
        );
        let output = self.root.join("preview-host.toml");
        match std::fs::symlink_metadata(&output) {
            Ok(metadata) if !metadata.file_type().is_file() => {
                bail!("managed preview host manifest must be a regular file")
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(error).context("cannot inspect managed preview host manifest");
            }
        }
        process::write_if_changed(&output, toml::to_string(&host)?)?;
        Ok(Some(output))
    }
}

pub fn devtools(args: &DevtoolsArgs) -> Result<()> {
    let plan = Plan::find(Kind::Devtools, &args.which)?;
    if args.install {
        return plan.install(&args.which);
    }
    let mut command = plan.launch()?;
    if let Some(pid) = args.target_pid {
        command.arg("--target-pid").arg(pid.to_string());
    }
    process::run(&mut command)
}

pub fn preview(args: &PreviewArgs) -> Result<()> {
    let plan = Plan::find(Kind::Preview, &args.which)?;
    if args.install {
        return plan.install(&args.which);
    }
    let mut command = plan.launch()?;
    command.arg("start").arg(&plan.sdk.dir);
    for (on, flag) in [
        (args.web_server, "--web-server"),
        (args.headless, "--headless"),
        (args.machine, "--machine"),
        (args.watch, "--watch"),
        (args.no_watch, "--no-watch"),
        (args.restart_on_stdin, "--restart-on-stdin"),
        (args.online, "--online"),
        (
            args.which.cargo.locked || args.which.cargo.frozen,
            "--locked",
        ),
    ] {
        if on {
            command.arg(flag);
        }
    }
    if let Some(path) = &args.preference_file {
        command.arg("--preference-file").arg(absolute(path)?);
    }
    if let Some(path) = &args.target_dir {
        command.arg("--target-dir").arg(absolute(path)?);
    }
    if let Some(manifest) = plan.preview_manifest()? {
        command.arg("--host-manifest").arg(manifest);
    }
    process::run(&mut command)
}

fn absolute(path: &Path) -> Result<PathBuf> {
    std::path::absolute(path).context("invalid preview path")
}
