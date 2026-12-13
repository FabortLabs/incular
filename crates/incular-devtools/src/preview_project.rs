//! Resolve a preview project before generating files or starting a host.

use std::{
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

use crate::preview_manifest::PreviewManifest;

/// The selected package and its Cargo workspace for one preview invocation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewProject {
    selected_manifest: PathBuf,
    root_manifest: PathBuf,
}

/// Failure to locate an input project. None of these errors writes a scaffold.
#[derive(Debug, thiserror::Error)]
pub enum PreviewProjectError {
    /// A preview invocation takes at most one directory.
    #[error("Only one project directory should be provided.")]
    MultipleDirectories,
    /// The supplied path does not name an accessible directory.
    #[error("Could not find project directory {path}")]
    DirectoryNotFound {
        /// The path submitted by the caller.
        path: PathBuf,
    },
    /// The resolved directory does not immediately contain a Cargo.toml.
    #[error("{path} is not a Cargo project directory")]
    MissingManifest {
        /// The canonical project directory.
        path: PathBuf,
    },
    /// Filesystem resolution failed for an existing input.
    #[error("could not inspect preview project at {path}: {source}")]
    Io {
        /// The affected path.
        path: PathBuf,
        /// Underlying filesystem error.
        #[source]
        source: io::Error,
    },
    /// There was no usable Cargo command.
    #[error("could not run Cargo workspace discovery: {0}")]
    CargoUnavailable(#[source] io::Error),
    /// Cargo rejected the project or workspace configuration.
    #[error("Cargo could not locate the preview workspace: {0}")]
    CargoRejected(String),
    /// Cargo did not provide the workspace manifest in its response.
    #[error("Cargo returned no valid workspace manifest")]
    InvalidCargoResponse,
}

impl PreviewProject {
    /// Locates the selected project (the explicitly supplied directory, or
    /// the invocation directory) and its workspace root. Uses Cargo's own
    /// workspace resolution, offline and without changing the lockfile.
    /// This phase never builds code or writes the preview scaffold.
    pub fn locate(
        invocation_directory: &Path,
        project_directories: &[PathBuf],
    ) -> Result<Self, PreviewProjectError> {
        let (reported, candidate) = match project_directories {
            [] => (invocation_directory, invocation_directory.to_owned()),
            [provided] => (provided.as_path(), invocation_directory.join(provided)),
            _ => return Err(PreviewProjectError::MultipleDirectories),
        };
        let directory = fs::canonicalize(&candidate).map_err(|source| {
            if matches!(
                source.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) {
                PreviewProjectError::DirectoryNotFound {
                    path: reported.to_owned(),
                }
            } else {
                Self::io(&candidate, source)
            }
        })?;
        if !directory.is_dir() {
            return Err(PreviewProjectError::DirectoryNotFound {
                path: reported.to_owned(),
            });
        }
        let selected_manifest = directory.join("Cargo.toml");
        match fs::metadata(&selected_manifest) {
            Ok(metadata) if metadata.is_file() => {}
            Ok(_) => return Err(PreviewProjectError::MissingManifest { path: directory }),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Err(PreviewProjectError::MissingManifest { path: directory });
            }
            Err(source) => return Err(Self::io(&selected_manifest, source)),
        }

        let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
        let response = Command::new(cargo)
            .current_dir(&directory)
            .args([
                "locate-project",
                "--workspace",
                "--frozen",
                "--message-format",
                "json",
            ])
            .arg("--manifest-path")
            .arg(&selected_manifest)
            .output()
            .map_err(PreviewProjectError::CargoUnavailable)?;
        if !response.status.success() {
            return Err(PreviewProjectError::CargoRejected(
                String::from_utf8_lossy(&response.stderr).trim().to_owned(),
            ));
        }
        let output: serde_json::Value = serde_json::from_slice(&response.stdout)
            .map_err(|_| PreviewProjectError::InvalidCargoResponse)?;
        let root = output
            .get("root")
            .and_then(serde_json::Value::as_str)
            .map(PathBuf::from)
            .filter(|root| root.is_absolute() && root.is_file())
            .ok_or(PreviewProjectError::InvalidCargoResponse)?;
        let root_manifest = fs::canonicalize(&root).map_err(|source| Self::io(&root, source))?;
        Ok(Self {
            selected_manifest,
            root_manifest,
        })
    }

    fn io(path: &Path, source: io::Error) -> PreviewProjectError {
        PreviewProjectError::Io {
            path: path.to_owned(),
            source,
        }
    }

    /// Cargo.toml directly selected by the invocation.
    #[must_use]
    pub fn selected_manifest(&self) -> &Path {
        &self.selected_manifest
    }

    /// Cargo.toml of the workspace root, or the selected standalone project.
    #[must_use]
    pub fn root_manifest(&self) -> &Path {
        &self.root_manifest
    }

    /// The generated directory belongs to the workspace, not the selected
    /// package. This accessor does not create it.
    #[must_use]
    pub fn scaffold_path(&self) -> PathBuf {
        self.root_manifest.with_file_name(".widget_preview")
    }

    /// A preview cache rooted in the discovered project. A caller with an
    /// analyzed dependency graph may also supply its member manifests.
    #[must_use]
    pub fn preview_manifest(&self, sdk_version: impl Into<String>) -> PreviewManifest {
        PreviewManifest::new(self.scaffold_path(), sdk_version, &self.root_manifest)
    }
}
