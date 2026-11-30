//! Prepares a workspace's native preview Cargo inputs and generated registry.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    process::Command,
};

use serde_json::Value;

use crate::{
    preview_codegen::{PreviewCodegenError, generate_preview_registry},
    preview_discovery::{PreviewDiscoveryError, discover_library_previews},
    preview_manifest::{
        PreviewManifestError, PreviewRegeneration, PreviewScaffoldPreparationError,
    },
    preview_project::{PreviewProject, PreviewProjectError},
};

/// How an invocation changed the generated preview project.
#[derive(Debug, Eq, PartialEq)]
pub struct PreviewSourcePreparation {
    /// Cargo scaffold and dependency metadata outcome.
    pub cargo: PreviewRegeneration,
    /// Whether the generated Rust registry was created or replaced.
    pub registry_changed: bool,
    /// Number of factories in the prepared registry.
    pub preview_count: usize,
    /// Location of the registry module in the scaffold.
    pub registry_path: PathBuf,
}

/// A selected project could not generate a native registry.
#[derive(Debug, thiserror::Error)]
pub enum PreviewSourceScaffoldError {
    /// Cargo could not describe the available library targets.
    #[error(transparent)]
    Project(#[from] PreviewProjectError),
    /// Cargo's response did not describe the selected workspace.
    #[error("Cargo returned incomplete native preview workspace metadata")]
    InvalidMetadata,
    /// Source discovery failed; the previous registry was not replaced.
    #[error(transparent)]
    Discovery(#[from] PreviewDiscoveryError),
    /// A discovered factory could not be represented in the registry.
    #[error(transparent)]
    Codegen(#[from] PreviewCodegenError),
    /// The Cargo scaffold could not be prepared.
    #[error(transparent)]
    Scaffold(#[from] PreviewScaffoldPreparationError),
    /// The generated registry file could not be updated.
    #[error(transparent)]
    Registry(#[from] PreviewManifestError),
}

impl PreviewProject {
    /// Scans importable Cargo libraries in the selected workspace and prepares
    /// their Cargo scaffold and Rust registry. Unchanged files are not
    /// rewritten; malformed project source cannot replace the last registry.
    /// Cargo runs metadata discovery offline and never builds app code here.
    /// The caller owns compiling and launching the assembled preview host.
    pub fn prepare_source_scaffold(
        &self,
        sdk_version: impl Into<String>,
        host_cargo_template: &str,
    ) -> Result<PreviewSourcePreparation, PreviewSourceScaffoldError> {
        let metadata = self.source_metadata()?;
        let mut manifests = Vec::new();
        let mut previews = Vec::new();
        for package in metadata.packages()? {
            let name = string(package, "name")?;
            let manifest = PathBuf::from(string(package, "manifest_path")?);
            let directory = manifest
                .parent()
                .filter(|path| path.is_absolute())
                .ok_or(PreviewSourceScaffoldError::InvalidMetadata)?;
            for target in array(package, "targets")? {
                let kinds = array(target, "kind")?;
                if !kinds
                    .iter()
                    .any(|kind| matches!(kind.as_str(), Some("lib" | "rlib" | "dylib")))
                {
                    continue;
                }
                let library = string(target, "name")?;
                let source = Path::new(string(target, "src_path")?);
                if !source.is_absolute() {
                    return Err(PreviewSourceScaffoldError::InvalidMetadata);
                }
                previews.extend(discover_library_previews(name, library, directory, source)?);
            }
            if manifest != self.root_manifest() {
                manifests.push(manifest);
            }
        }
        let source = generate_preview_registry([], &previews)?;
        let scaffold = self
            .preview_manifest(sdk_version)
            .workspace_members(manifests);
        let cargo = scaffold.prepare_cargo_scaffold(host_cargo_template)?;
        let registry_changed = scaffold.write_preview_registry(&source)?;
        Ok(PreviewSourcePreparation {
            cargo,
            registry_changed,
            preview_count: previews.len(),
            registry_path: self.scaffold_path().join("src/generated_previews.rs"),
        })
    }

    fn source_metadata(&self) -> Result<Metadata, PreviewSourceScaffoldError> {
        let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
        let manifest = self.selected_manifest();
        let directory = manifest
            .parent()
            .ok_or(PreviewSourceScaffoldError::InvalidMetadata)?;
        let response = Command::new(cargo)
            .current_dir(directory)
            .args([
                "metadata",
                "--no-deps",
                "--frozen",
                "--format-version",
                "1",
                "--manifest-path",
            ])
            .arg(manifest)
            .output()
            .map_err(PreviewProjectError::CargoUnavailable)?;
        if !response.status.success() {
            return Err(PreviewProjectError::CargoRejected(
                String::from_utf8_lossy(&response.stderr).trim().to_owned(),
            )
            .into());
        }
        let output: Value = serde_json::from_slice(&response.stdout)
            .map_err(|_| PreviewSourceScaffoldError::InvalidMetadata)?;
        let workspace_root = Path::new(string(&output, "workspace_root")?);
        if workspace_root.canonicalize().ok().as_deref() != self.root_manifest().parent() {
            return Err(PreviewSourceScaffoldError::InvalidMetadata);
        }
        Ok(Metadata(output))
    }
}

struct Metadata(Value);

impl Metadata {
    fn packages(&self) -> Result<Vec<&Value>, PreviewSourceScaffoldError> {
        let members = array(&self.0, "workspace_members")?
            .iter()
            .map(|member| {
                member
                    .as_str()
                    .ok_or(PreviewSourceScaffoldError::InvalidMetadata)
            })
            .collect::<Result<HashSet<_>, _>>()?;
        let mut packages = Vec::with_capacity(members.len());
        for package in array(&self.0, "packages")? {
            if members.contains(string(package, "id")?) {
                packages.push((string(package, "manifest_path")?, package));
            }
        }
        if members.len() != packages.len() {
            return Err(PreviewSourceScaffoldError::InvalidMetadata);
        }
        packages.sort_unstable_by_key(|(path, _)| *path);
        Ok(packages.into_iter().map(|(_, package)| package).collect())
    }
}

fn string<'a>(object: &'a Value, key: &str) -> Result<&'a str, PreviewSourceScaffoldError> {
    object
        .get(key)
        .and_then(Value::as_str)
        .ok_or(PreviewSourceScaffoldError::InvalidMetadata)
}

fn array<'a>(object: &'a Value, key: &str) -> Result<&'a [Value], PreviewSourceScaffoldError> {
    object
        .get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .ok_or(PreviewSourceScaffoldError::InvalidMetadata)
}
