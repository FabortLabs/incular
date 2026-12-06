//! Browser packaging for an already compiled WebGPU preview.

use std::{
    ffi::OsStr,
    fs, io,
    path::{Path, PathBuf},
    process::{Command, Output},
};

use crate::preview_manifest::{PreviewManifest, PreviewManifestError};

const DEFAULT_ENTRYPOINT: &str = r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Incular widget previews</title>
</head>
<body style="margin:0">
<script type="module">
import init from './app.js';
await init();
</script>
</body>
</html>
"#;

/// Why packaging could not produce a complete browser bundle.
#[derive(Debug, thiserror::Error)]
pub enum PreviewWebBundleError {
    /// A filesystem or subprocess I/O failure.
    #[error("preview bundle I/O: {0}")]
    Io(#[from] io::Error),
    /// A selected project asset could not be copied safely.
    #[error("could not copy preview web assets: {0}")]
    Assets(#[from] PreviewManifestError),
    /// Cargo's lockfile is not valid TOML.
    #[error("invalid preview Cargo.lock: {0}")]
    InvalidLock(#[from] toml::de::Error),
    /// The lockfile does not identify a unique usable binding generator.
    #[error("preview Cargo.lock must select exactly one wasm-bindgen version")]
    AmbiguousBindingVersion,
    /// The installed generator cannot be used with the locked application.
    #[error("preview requires wasm-bindgen {expected}, but the tool reports {reported}")]
    BindingVersion {
        /// Version required by the build's Cargo.lock.
        expected: String,
        /// Text reported by the executable.
        reported: String,
    },
    /// The configured generator could not be started.
    #[error(
        "could not run wasm-bindgen executable {executable:?}: {source}; install the locked wasm-bindgen-cli version or supply its path with --wasm-bindgen"
    )]
    BindingToolUnavailable {
        /// Configured executable, which may be a PATH lookup name.
        executable: std::ffi::OsString,
        /// Error from attempting to start the executable.
        #[source]
        source: io::Error,
    },
    /// The generator returned a failure status.
    #[error("wasm-bindgen {operation} failed ({status}): {stderr}")]
    ToolFailed {
        /// Generator operation that was running.
        operation: &'static str,
        /// Subprocess exit status.
        status: std::process::ExitStatus,
        /// Diagnostic text from the subprocess.
        stderr: String,
    },
    /// A file in the supplied web directory conflicts with generated output.
    #[error("web asset conflicts with generated preview output: {0}")]
    AssetCollision(PathBuf),
    /// The binding generator did not write both required outputs.
    #[error("wasm-bindgen did not produce regular {0} output")]
    MissingOutput(&'static str),
}

/// Owns an isolated web directory from a compiled preview and its public assets.
///
/// The directory is removed on drop. A caller can pass [Self::path] to
/// [crate::preview_web_server::PreviewWebServer::start], which takes its
/// own snapshot during startup.
pub struct PreviewWebBundle {
    _stage: tempfile::TempDir,
    web: PathBuf,
}

/// Remembers a successful executable probe across the isolated Cargo build.
pub(crate) struct ProbedBindingGenerator<'a> {
    command: &'a OsStr,
    version: String,
}

impl<'a> ProbedBindingGenerator<'a> {
    pub(crate) fn probe(command: &'a OsStr) -> Result<Self, PreviewWebBundleError> {
        let version = Command::new(command)
            .arg("--version")
            .output()
            .map_err(|source| PreviewWebBundleError::BindingToolUnavailable {
                executable: command.to_os_string(),
                source,
            })?;
        let version = tool_result("version check", version)?;
        Ok(Self {
            command,
            version: String::from_utf8_lossy(&version.stdout).trim().to_owned(),
        })
    }

    pub(crate) fn validate_lock(&self, lock: &Path) -> Result<(), PreviewWebBundleError> {
        self.validate_version(locked_binding_version(&fs::read_to_string(lock)?)?)
    }

    fn validate_version(&self, expected: String) -> Result<(), PreviewWebBundleError> {
        if self.version.strip_prefix("wasm-bindgen ") != Some(expected.as_str()) {
            return Err(PreviewWebBundleError::BindingVersion {
                expected,
                reported: self.version.clone(),
            });
        }
        Ok(())
    }
}

impl PreviewWebBundle {
    /// Copies optional custom assets, supplies a neutral index when none is
    /// present, and generates the browser JavaScript and WASM with the
    /// version of `wasm-bindgen` recorded in the supplied Cargo.lock.
    ///
    /// All output is isolated; neither the source assets nor build output
    /// is modified. This does not invoke Cargo or open a browser.
    ///
    /// # Errors
    /// Returns an error for invalid inputs, incompatible tools, generator
    /// failure, or a collision with a file in the supplied web directory.
    pub fn prepare(
        compiled_wasm: &Path,
        cargo_lock: &Path,
        custom_web: Option<&Path>,
        wasm_bindgen: &OsStr,
    ) -> Result<Self, PreviewWebBundleError> {
        let wanted = locked_binding_version(&fs::read_to_string(cargo_lock)?)?;
        let generator = ProbedBindingGenerator::probe(wasm_bindgen)?;
        Self::prepare_with_version(compiled_wasm, custom_web, &generator, wanted)
    }

    pub(crate) fn prepare_with_probed_generator(
        compiled_wasm: &Path,
        cargo_lock: &Path,
        custom_web: Option<&Path>,
        generator: &ProbedBindingGenerator<'_>,
    ) -> Result<Self, PreviewWebBundleError> {
        let wanted = locked_binding_version(&fs::read_to_string(cargo_lock)?)?;
        Self::prepare_with_version(compiled_wasm, custom_web, generator, wanted)
    }

    fn prepare_with_version(
        compiled_wasm: &Path,
        custom_web: Option<&Path>,
        generator: &ProbedBindingGenerator<'_>,
        wanted: String,
    ) -> Result<Self, PreviewWebBundleError> {
        generator.validate_version(wanted)?;

        let stage = tempfile::Builder::new()
            .prefix("incular-preview-web-")
            .tempdir()?;
        let web = stage.path().join("web");
        if let Some(custom_web) = custom_web {
            if !fs::symlink_metadata(custom_web)?.file_type().is_dir() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "preview web assets must be a real directory",
                )
                .into());
            }
            PreviewManifest::copy_web_directory(custom_web, &web)?;
        } else {
            fs::create_dir(&web)?;
        }
        ensure_entrypoint(&web)?;

        let generated = stage.path().join("generated");
        fs::create_dir(&generated)?;
        let output = Command::new(generator.command)
            .args(["--target", "web", "--no-typescript", "--out-dir"])
            .arg(&generated)
            .args(["--out-name", "app"])
            .arg(compiled_wasm)
            .output()?;
        tool_result("browser binding generation", output)?;
        for required in ["app.js", "app_bg.wasm"] {
            if !fs::symlink_metadata(generated.join(required))
                .is_ok_and(|info| info.file_type().is_file())
            {
                return Err(PreviewWebBundleError::MissingOutput(required));
            }
        }
        for output in fs::read_dir(&generated)? {
            let output = output?;
            let destination = web.join(output.file_name());
            match fs::symlink_metadata(&destination) {
                Ok(_) => return Err(PreviewWebBundleError::AssetCollision(destination)),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
            fs::rename(output.path(), destination)?;
        }
        Ok(Self { _stage: stage, web })
    }

    /// Root of the generated public browser bundle.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.web
    }
}

fn ensure_entrypoint(web: &Path) -> io::Result<()> {
    let entry = web.join("index.html");
    match fs::symlink_metadata(&entry) {
        Ok(info) if info.file_type().is_file() => Ok(()),
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "preview index.html must be a regular file",
        )),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            fs::write(entry, DEFAULT_ENTRYPOINT)
        }
        Err(error) => Err(error),
    }
}

fn locked_binding_version(lock: &str) -> Result<String, PreviewWebBundleError> {
    let lock: toml::Value = toml::from_str(lock)?;
    let mut versions = lock
        .get("package")
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .filter(|package| package.get("name").and_then(toml::Value::as_str) == Some("wasm-bindgen"))
        .map(|package| package.get("version").and_then(toml::Value::as_str));
    match (versions.next(), versions.next()) {
        (Some(Some(version)), None) if !version.is_empty() => Ok(version.to_owned()),
        _ => Err(PreviewWebBundleError::AmbiguousBindingVersion),
    }
}

fn tool_result(operation: &'static str, output: Output) -> Result<Output, PreviewWebBundleError> {
    if !output.status.success() {
        return Err(PreviewWebBundleError::ToolFailed {
            operation,
            status: output.status,
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        });
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_gate_requires_one_locked_binding_package() {
        let lock = "[[package]]\nname='wasm-bindgen'\nversion='0.2.5'\n";
        assert_eq!(locked_binding_version(lock).unwrap(), "0.2.5");
        assert!(matches!(
            locked_binding_version(&format!("{lock}{lock}")),
            Err(PreviewWebBundleError::AmbiguousBindingVersion)
        ));
        assert!(matches!(
            locked_binding_version("version = 4"),
            Err(PreviewWebBundleError::AmbiguousBindingVersion)
        ));
    }

    #[test]
    fn default_entrypoint_is_written_only_when_missing() {
        let web = tempfile::tempdir().unwrap();
        ensure_entrypoint(web.path()).unwrap();
        let index = web.path().join("index.html");
        let html = fs::read_to_string(&index).unwrap();
        assert!(html.contains("import init from './app.js'"));
        assert!(html.contains("await init()"));
        fs::write(&index, "custom index").unwrap();
        ensure_entrypoint(web.path()).unwrap();
        assert_eq!(fs::read_to_string(index).unwrap(), "custom index");
    }

    #[cfg(unix)]
    #[test]
    fn probed_binding_version_is_reused_for_both_lock_validation_and_generation() {
        use std::os::unix::fs::PermissionsExt;

        let root = tempfile::tempdir().unwrap();
        let executable = root.path().join("fake-wasm-bindgen");
        fs::write(
            &executable,
            r#"#!/bin/sh
log="${0%/*}/calls"
if [ "$1" = --version ]; then
    printf 'probe\n' >> "$log"
    printf 'wasm-bindgen 0.2.5\n'
    exit 0
fi
printf 'generate\n' >> "$log"
while [ "$#" -gt 0 ]; do
    if [ "$1" = --out-dir ]; then
        printf 'mock js' > "$2/app.js"
        printf 'mock wasm' > "$2/app_bg.wasm"
        exit 0
    fi
    shift
done
exit 3
"#,
        )
        .unwrap();
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o755)).unwrap();
        let lock = root.path().join("Cargo.lock");
        let wasm = root.path().join("compiled.wasm");
        fs::write(&wasm, "mock input").unwrap();
        let generator = ProbedBindingGenerator::probe(executable.as_os_str()).unwrap();
        let write_lock = |version| {
            fs::write(
                &lock,
                format!("[[package]]\nname='wasm-bindgen'\nversion='{version}'\n"),
            )
            .unwrap();
        };
        write_lock("0.2.6");
        assert!(matches!(
            PreviewWebBundle::prepare_with_probed_generator(&wasm, &lock, None, &generator),
            Err(PreviewWebBundleError::BindingVersion { expected, .. }) if expected == "0.2.6"
        ));
        write_lock("0.2.5");
        let bundle =
            PreviewWebBundle::prepare_with_probed_generator(&wasm, &lock, None, &generator)
                .unwrap();
        assert_eq!(
            fs::read_to_string(bundle.path().join("app.js")).unwrap(),
            "mock js"
        );
        assert_eq!(
            fs::read_to_string(root.path().join("calls")).unwrap(),
            "probe\ngenerate\n"
        );
    }
}
