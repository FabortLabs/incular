//! Versioned cache metadata for a design-system-neutral widget preview
//! scaffold. The host supplies the location and Cargo workspace members.

use std::{
    collections::BTreeMap,
    fs, io,
    io::Write,
    path::{Path, PathBuf},
};

use serde_json::{Value, json};

use crate::preview_changes::PreviewChangeRouter;

/// Filesystem-backed metadata for an existing or future preview scaffold.
/// Tracks invalidation and writes the generated host's local dependencies;
/// it does not launch a preview process.
#[derive(Clone, Debug)]
pub struct PreviewManifest {
    scaffold: PathBuf,
    sdk_version: String,
    root_manifest: PathBuf,
    members: Vec<PathBuf>,
}

/// Work the host must perform before opening an up-to-date preview.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PreviewRegeneration {
    /// Scaffold and source dependency metadata are both current.
    None,
    /// Keep the scaffold but regenerate its dependency metadata.
    ProjectMetadata,
    /// Regenerate the scaffold itself.
    Scaffold(PreviewScaffoldInvalidation),
}

/// The durable metadata reason for rebuilding a preview scaffold.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PreviewScaffoldInvalidation {
    /// The generated directory does not exist yet.
    #[error("the widget preview scaffold is missing")]
    MissingScaffold,
    /// The manifest is absent, incomplete, or not valid JSON.
    #[error("the widget preview manifest is missing or invalid")]
    InvalidManifest,
    /// The generated Cargo host manifest is missing.
    #[error("the Cargo preview host manifest is missing")]
    MissingHostManifest,
    /// The cached output differs from the generated Cargo manifest.
    #[error("the generated Cargo preview host manifest changed")]
    HostManifestChanged,
    /// The shipped preview host template no longer matches the generated copy.
    #[error("the Cargo preview host template changed")]
    HostTemplateChanged,
    /// The on-disk manifest was written by a different schema.
    #[error("the widget preview manifest format changed")]
    ManifestVersionChanged,
    /// The scaffold was generated for a different SDK identity.
    #[error("the widget preview scaffold was generated with SDK {generated}, not {current}")]
    SdkVersionChanged {
        /// SDK identity originally recorded.
        generated: String,
        /// SDK identity in use now.
        current: String,
    },
}

/// A file or Cargo manifest error that cannot be repaired by treating
/// the preview cache as stale.
#[derive(Debug, thiserror::Error)]
pub enum PreviewManifestError {
    /// A manifest read or atomic write failed.
    #[error("preview metadata I/O at {path}: {source}")]
    Io {
        /// The affected file or scaffold directory.
        path: PathBuf,
        /// Underlying filesystem error.
        #[source]
        source: io::Error,
    },
    /// A Cargo manifest was present but contained invalid TOML.
    #[error("invalid Cargo preview input manifest at {path}: {source}")]
    Syntax {
        /// Project manifest with the invalid syntax.
        path: PathBuf,
        /// Underlying TOML parser error.
        #[source]
        source: Box<toml::de::Error>,
    },
}

/// Failure to prepare a reusable Cargo preview scaffold.
#[derive(Debug, thiserror::Error)]
pub enum PreviewScaffoldPreparationError {
    /// Preview cache metadata could not be read or updated.
    #[error(transparent)]
    Metadata(#[from] PreviewManifestError),
    /// The generated Cargo manifest or a dependency could not be prepared.
    #[error(transparent)]
    Dependencies(#[from] crate::preview_dependencies::PreviewDependenciesError),
}

impl PreviewManifest {
    /// Name of the generated file in the scaffold's directory.
    pub const FILE_NAME: &str = "preview_manifest.json";
    /// Incular's format. This stores Cargo files, not Flutter pubspecs.
    pub const VERSION: &str = "1";
    const PROJECT_HASHES: &str = "project-manifest-hashes";
    const HOST_TEMPLATE_HASH: &str = "cargo-host-template-hash";
    const HOST_MANIFEST_HASH: &str = "cargo-host-manifest-hash";

    /// Binds the host's scaffold to an SDK identity and root Cargo.toml.
    #[must_use]
    pub fn new(
        scaffold: impl Into<PathBuf>,
        sdk_version: impl Into<String>,
        root_manifest: impl Into<PathBuf>,
    ) -> Self {
        Self {
            scaffold: scaffold.into(),
            sdk_version: sdk_version.into(),
            root_manifest: root_manifest.into(),
            members: Vec::new(),
        }
    }

    /// Sets the current workspace member manifests (Cargo.toml files).
    /// Missing members are ignored; the root always has an identity.
    #[must_use]
    pub fn workspace_members(mut self, members: impl IntoIterator<Item = PathBuf>) -> Self {
        self.members = members.into_iter().collect();
        self
    }

    /// Populates the scaffold's Cargo.toml from an unmodified host template.
    /// Workspace packages are path dependencies and local patches in that file.
    ///
    /// # Errors
    /// Returns an error if an input manifest or the output cannot be used.
    pub fn write_scaffold_dependencies(
        &self,
        host_template: &str,
    ) -> Result<(), crate::preview_dependencies::PreviewDependenciesError> {
        self.write_cargo_output(host_template).map(|_| ())
    }

    fn write_cargo_output(
        &self,
        host_template: &str,
    ) -> Result<String, crate::preview_dependencies::PreviewDependenciesError> {
        let projects = std::iter::once(self.root_manifest.as_path()).chain(
            self.members
                .iter()
                .map(PathBuf::as_path)
                .filter(|member| member.is_file()),
        );
        crate::preview_dependencies::write_from_template(
            &self.scaffold.join("Cargo.toml"),
            host_template,
            projects,
        )
    }

    /// Creates or refreshes the Cargo portion of a preview scaffold.
    /// Reopening an unchanged scaffold does not rewrite its manifest or
    /// metadata. A missing or changed generated Cargo.toml and a changed
    /// host template are repaired independently of project dependencies.
    /// A missing host lock can use the workspace's existing lock as a seed.
    pub fn prepare_cargo_scaffold(
        &self,
        host_template: &str,
    ) -> Result<PreviewRegeneration, PreviewScaffoldPreparationError> {
        let template_hash = fingerprint(host_template.bytes());
        let host = self.scaffold.join("Cargo.toml");
        let host_lock = self.scaffold.join("Cargo.lock");
        for (path, directory) in [
            (self.scaffold.clone(), true),
            (host.clone(), false),
            (host_lock.clone(), false),
            (self.path(), false),
        ] {
            match fs::symlink_metadata(&path) {
                Ok(metadata)
                    if if directory {
                        metadata.is_dir()
                    } else {
                        metadata.is_file()
                    } => {}
                Ok(_) => {
                    return Err(Self::io(
                        &path,
                        io::Error::new(
                            io::ErrorKind::InvalidInput,
                            "preview cache entries must not be symlinks or unexpected file types",
                        ),
                    )
                    .into());
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(Self::io(&path, error).into()),
            }
        }
        let mut work = self.regeneration()?;
        if !matches!(work, PreviewRegeneration::Scaffold(_)) {
            if !host.try_exists().map_err(|error| Self::io(&host, error))? {
                work =
                    PreviewRegeneration::Scaffold(PreviewScaffoldInvalidation::MissingHostManifest);
            }
            if !matches!(work, PreviewRegeneration::Scaffold(_)) {
                let cached = self.read_manifest()?;
                if cached
                    .as_ref()
                    .and_then(|manifest| manifest.get(Self::HOST_TEMPLATE_HASH))
                    .and_then(Value::as_str)
                    != Some(template_hash.as_str())
                {
                    work = PreviewRegeneration::Scaffold(
                        PreviewScaffoldInvalidation::HostTemplateChanged,
                    );
                } else {
                    let expected = cached
                        .as_ref()
                        .and_then(|manifest| manifest.get(Self::HOST_MANIFEST_HASH))
                        .and_then(Value::as_str);
                    let generated = fs::read(&host).map_err(|error| Self::io(&host, error))?;
                    let actual = fingerprint(generated.into_iter());
                    if expected != Some(actual.as_str()) {
                        // Older metadata without an output digest is repaired once.
                        work = PreviewRegeneration::Scaffold(
                            PreviewScaffoldInvalidation::HostManifestChanged,
                        );
                    }
                }
            }
        }
        if work != PreviewRegeneration::None {
            // Record the exact bytes this build emitted, not a second disk
            // read that might already belong to another preview process.
            let generated = self.write_cargo_output(host_template)?;
            let metadata = json!({
                "version": Self::VERSION,
                "sdk-version": self.sdk_version,
                Self::PROJECT_HASHES: self.project_hashes()?,
                Self::HOST_TEMPLATE_HASH: template_hash,
                Self::HOST_MANIFEST_HASH: fingerprint(generated.bytes()),
            });
            self.write_manifest(&metadata)?;
        }
        self.seed_host_lockfile(&host_lock)?;
        Ok(work)
    }

    fn seed_host_lockfile(&self, host_lock: &Path) -> Result<(), PreviewManifestError> {
        match fs::symlink_metadata(host_lock) {
            Ok(metadata) if metadata.is_file() => return Ok(()),
            Ok(_) => {
                return Err(Self::io(
                    host_lock,
                    io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "expected a regular preview lockfile",
                    ),
                ));
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => return Err(Self::io(host_lock, err)),
        }
        let source = self.root_manifest.with_file_name("Cargo.lock");
        match fs::symlink_metadata(&source) {
            Ok(metadata) if metadata.is_file() => {}
            // The original lock is an optional seed. Do not follow links
            // or read unusual file types supplied by a source workspace.
            Ok(_) => return Ok(()),
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(err) => return Err(Self::io(&source, err)),
        }

        let mut input = fs::File::open(&source).map_err(|err| Self::io(&source, err))?;
        let mut output = tempfile::NamedTempFile::new_in(&self.scaffold)
            .map_err(|err| Self::io(host_lock, err))?;
        io::copy(&mut input, &mut output).map_err(|err| Self::io(host_lock, err))?;
        match output.persist_noclobber(host_lock) {
            Ok(_) => Ok(()),
            // Another prepared host may have locked its own graph meanwhile.
            Err(err)
                if err.error.kind() == io::ErrorKind::AlreadyExists
                    && fs::symlink_metadata(host_lock).is_ok_and(|metadata| metadata.is_file()) =>
            {
                Ok(())
            }
            Err(err) => Err(Self::io(host_lock, err.error)),
        }
    }

    #[cfg(feature = "preview-discovery")]
    pub(crate) fn write_preview_registry(
        &self,
        source: &str,
    ) -> Result<bool, PreviewManifestError> {
        self.write_generated_preview_source("generated_previews.rs", source)
    }

    #[cfg(feature = "preview-discovery")]
    pub(crate) fn write_web_preview_entrypoint(
        &self,
        source: &str,
    ) -> Result<bool, PreviewManifestError> {
        self.write_generated_preview_source("lib.rs", source)
    }

    #[cfg(feature = "preview-discovery")]
    fn write_generated_preview_source(
        &self,
        filename: &'static str,
        source: &str,
    ) -> Result<bool, PreviewManifestError> {
        let directory = self.scaffold.join("src");
        let output = directory.join(filename);
        let require_kind = |path: &Path, is_dir: bool| match fs::symlink_metadata(path) {
            Ok(metadata)
                if if is_dir {
                    metadata.is_dir()
                } else {
                    metadata.is_file()
                } =>
            {
                Ok(true)
            }
            Ok(_) => Err(Self::io(
                path,
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "preview source paths must not be symlinks or unexpected file types",
                ),
            )),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(Self::io(path, error)),
        };
        if !require_kind(&self.scaffold, true)? {
            return Err(Self::io(
                &self.scaffold,
                io::Error::new(io::ErrorKind::NotFound, "no generated preview scaffold"),
            ));
        }
        if !require_kind(&directory, true)? {
            fs::create_dir(&directory).map_err(|error| Self::io(&directory, error))?;
        }
        if require_kind(&output, false)?
            && fs::read(&output).map_err(|error| Self::io(&output, error))? == source.as_bytes()
        {
            return Ok(false);
        }
        let mut temporary = tempfile::NamedTempFile::new_in(&directory)
            .map_err(|error| Self::io(&output, error))?;
        temporary
            .write_all(source.as_bytes())
            .map_err(|error| Self::io(&output, error))?;
        temporary
            .persist(&output)
            .map_err(|error| Self::io(&output, error.error))?;
        Ok(true)
    }

    /// Replaces a generated scaffold's optional web assets with a
    /// snapshot of the project root's `web` directory. Record the
    /// scaffold with [Self::generate] before calling this method. Returns false
    /// when the project has no custom web directory; generated defaults
    /// are left intact in that case.
    ///
    /// Copies into a sibling staging directory before replacing anything.
    /// Rejects symlinks and overlapping source and destination trees.
    /// Preserves files outside the scaffold's `web` child.
    pub fn sync_host_web_assets(&self) -> Result<bool, PreviewManifestError> {
        let source = self.root_manifest.with_file_name("web");
        let source_type = match fs::symlink_metadata(&source) {
            Ok(metadata) => metadata.file_type(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(Self::io(&source, error)),
        };
        if !source_type.is_dir() {
            return Err(Self::invalid_web_path(
                &source,
                "project web assets must be a real directory",
            ));
        }

        let scaffold_type = fs::symlink_metadata(&self.scaffold)
            .map_err(|error| Self::io(&self.scaffold, error))?
            .file_type();
        if !scaffold_type.is_dir() {
            return Err(Self::invalid_web_path(
                &self.scaffold,
                "preview scaffold must be a real directory",
            ));
        }
        let source = fs::canonicalize(&source).map_err(|error| Self::io(&source, error))?;
        let scaffold =
            fs::canonicalize(&self.scaffold).map_err(|error| Self::io(&self.scaffold, error))?;
        let destination = scaffold.join("web");
        if scaffold.starts_with(&source) || source.starts_with(&destination) {
            return Err(Self::invalid_web_path(
                &destination,
                "project web assets overlap the scaffold",
            ));
        }
        let marker = scaffold.join(Self::FILE_NAME);
        if !fs::symlink_metadata(&marker).is_ok_and(|metadata| metadata.file_type().is_file()) {
            return Err(Self::invalid_web_path(
                &marker,
                "not a generated preview scaffold",
            ));
        }
        let replace = match fs::symlink_metadata(&destination) {
            Ok(metadata) if metadata.file_type().is_dir() => true,
            Ok(_) => {
                return Err(Self::invalid_web_path(
                    &destination,
                    "scaffold web assets must be a real directory",
                ));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => false,
            Err(error) => return Err(Self::io(&destination, error)),
        };

        let transaction = tempfile::Builder::new()
            .prefix(".preview-web-")
            .tempdir_in(&scaffold)
            .map_err(|error| Self::io(&scaffold, error))?;
        let next = transaction.path().join("next");
        Self::copy_web_directory(&source, &next)?;
        let previous = transaction.path().join("previous");
        if replace {
            fs::rename(&destination, &previous).map_err(|error| Self::io(&destination, error))?;
        }
        if let Err(error) = fs::rename(&next, &destination) {
            if replace && let Err(rollback) = fs::rename(&previous, &destination) {
                let saved = transaction.keep().join("previous");
                return Err(Self::io(
                    &destination,
                    io::Error::new(
                        error.kind(),
                        format!(
                            "could not install web assets ({error}) or restore the previous copy ({rollback}); the previous copy is at {}",
                            saved.display(),
                        ),
                    ),
                ));
            }
            return Err(Self::io(&destination, error));
        }
        Ok(true)
    }

    fn invalid_web_path(path: &Path, reason: &'static str) -> PreviewManifestError {
        Self::io(path, io::Error::new(io::ErrorKind::InvalidInput, reason))
    }

    pub(crate) fn copy_web_directory(
        source: &Path,
        destination: &Path,
    ) -> Result<(), PreviewManifestError> {
        let mut folders = vec![(source.to_owned(), destination.to_owned())];
        while let Some((source, destination)) = folders.pop() {
            fs::create_dir(&destination).map_err(|error| Self::io(&destination, error))?;
            for entry in fs::read_dir(&source).map_err(|error| Self::io(&source, error))? {
                let entry = entry.map_err(|error| Self::io(&source, error))?;
                let from = entry.path();
                let to = destination.join(entry.file_name());
                let kind = entry.file_type().map_err(|error| Self::io(&from, error))?;
                if kind.is_dir() {
                    folders.push((from, to));
                } else if kind.is_file() {
                    fs::copy(&from, &to).map_err(|error| Self::io(&from, error))?;
                } else {
                    return Err(Self::invalid_web_path(
                        &from,
                        "web assets must be regular files or directories",
                    ));
                }
            }
        }
        Ok(())
    }

    /// Creates a change router using the same workspace manifests and
    /// generated scaffold path as this cache. It can be configured with
    /// additional Cargo target paths before a host starts watching.
    pub fn change_router(&self) -> io::Result<PreviewChangeRouter> {
        PreviewChangeRouter::for_workspace(&self.scaffold, &self.root_manifest, &self.members)
    }

    /// The metadata filename within this host's scaffold.
    #[must_use]
    pub fn path(&self) -> PathBuf {
        self.scaffold.join(Self::FILE_NAME)
    }

    /// Determines whether the scaffold needs a full rebuild, only a
    /// dependency-metadata refresh, or neither.
    pub fn regeneration(&self) -> Result<PreviewRegeneration, PreviewManifestError> {
        use PreviewRegeneration::{None as UpToDate, ProjectMetadata, Scaffold};
        use PreviewScaffoldInvalidation::{
            InvalidManifest, ManifestVersionChanged, MissingScaffold, SdkVersionChanged,
        };
        let scaffold_exists = self
            .scaffold
            .try_exists()
            .map_err(|source| Self::io(&self.scaffold, source))?;
        if !scaffold_exists {
            return Ok(Scaffold(MissingScaffold));
        }
        let Some(manifest) = self.read_manifest()? else {
            return Ok(Scaffold(InvalidManifest));
        };
        let (Some(version), Some(sdk)) = (
            manifest.get("version").and_then(Value::as_str),
            manifest.get("sdk-version").and_then(Value::as_str),
        ) else {
            return Ok(Scaffold(InvalidManifest));
        };
        if version != Self::VERSION {
            return Ok(Scaffold(ManifestVersionChanged));
        }
        if sdk != self.sdk_version {
            return Ok(Scaffold(SdkVersionChanged {
                generated: sdk.into(),
                current: self.sdk_version.clone(),
            }));
        }
        let hashes = json!(self.project_hashes()?);
        Ok(if manifest.get(Self::PROJECT_HASHES) == Some(&hashes) {
            UpToDate
        } else {
            ProjectMetadata
        })
    }

    /// Records a scaffold generation after the host has rendered its files.
    pub fn generate(&self) -> Result<(), PreviewManifestError> {
        let manifest = json!({
            "version": Self::VERSION,
            "sdk-version": self.sdk_version,
            Self::PROJECT_HASHES: self.project_hashes()?,
        });
        self.write_manifest(&manifest)
    }

    /// Records a dependency-only refresh without hiding an SDK mismatch.
    /// Returns false if there is no compatible scaffold to refresh.
    pub fn update_project_hashes(&self) -> Result<bool, PreviewManifestError> {
        let Some(mut manifest) = self.read_manifest()? else {
            return Ok(false);
        };
        if manifest.get("version").and_then(Value::as_str) != Some(Self::VERSION)
            || manifest.get("sdk-version").and_then(Value::as_str) != Some(&self.sdk_version)
        {
            return Ok(false);
        }
        manifest[Self::PROJECT_HASHES] = json!(self.project_hashes()?);
        self.write_manifest(&manifest)?;
        Ok(true)
    }

    fn read_manifest(&self) -> Result<Option<Value>, PreviewManifestError> {
        let path = self.path();
        match fs::read(&path) {
            Ok(bytes) => Ok(serde_json::from_slice::<Value>(&bytes)
                .ok()
                .filter(Value::is_object)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(source) => Err(Self::io(&path, source)),
        }
    }

    fn write_manifest(&self, value: &Value) -> Result<(), PreviewManifestError> {
        fs::create_dir_all(&self.scaffold).map_err(|source| Self::io(&self.scaffold, source))?;
        let path = self.path();
        let mut output = tempfile::NamedTempFile::new_in(&self.scaffold)
            .map_err(|source| Self::io(&path, source))?;
        serde_json::to_writer(output.as_file_mut(), value)
            .map_err(|error| Self::io(&path, io::Error::other(error)))?;
        output
            .flush()
            .and_then(|()| output.as_file().sync_all())
            .map_err(|source| Self::io(&path, source))?;
        output
            .persist(&path)
            .map_err(|error| Self::io(&path, error.error))?;
        Ok(())
    }

    fn project_hashes(&self) -> Result<BTreeMap<String, String>, PreviewManifestError> {
        let mut hashes = BTreeMap::new();
        for (root, path) in std::iter::once((true, &self.root_manifest))
            .chain(self.members.iter().map(|path| (false, path)))
        {
            let source = match fs::read_to_string(path) {
                Ok(source) => source,
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    if root {
                        String::new()
                    } else {
                        continue;
                    }
                }
                Err(source) => return Err(Self::io(path, source)),
            };
            let manifest: toml::Table =
                source
                    .parse()
                    .map_err(|source| PreviewManifestError::Syntax {
                        path: path.clone(),
                        source: Box::new(source),
                    })?;
            let path = std::path::absolute(path).map_err(|source| Self::io(path, source))?;
            let key = path.to_str().ok_or_else(|| {
                Self::io(
                    &path,
                    io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "preview manifest path is not UTF-8",
                    ),
                )
            })?;
            // Re-serialize parsed TOML to ignore comments and formatting.
            hashes.insert(key.to_owned(), fingerprint(manifest.to_string().bytes()));
        }
        Ok(hashes)
    }

    fn io(path: &Path, source: io::Error) -> PreviewManifestError {
        PreviewManifestError::Io {
            path: path.to_owned(),
            source,
        }
    }
}

// FNV-1a is a stable cache fingerprint, not an identity proof or a
// security digest.
fn fingerprint(bytes: impl Iterator<Item = u8>) -> String {
    let hash = bytes.fold(0xCBF2_9CE4_8422_2325u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01B3)
    });
    format!("{hash:016x}")
}
