//! Finding the app's files at run time: in its package, or where the author
//! keeps them.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use super::{INDEX_KEY, PACKAGE_DIRECTORY, cached};
use crate::{AssetBundle, AssetError, DirectoryAssetBundle, FontBytes};

/// The bundle of a running app that has files.
pub(super) fn locate() -> Option<Arc<dyn AssetBundle>> {
    if let Ok(executable) = std::env::current_exe()
        && let Some(bundle) = open_packaged(&executable)
    {
        return Some(cached(bundle));
    }
    // `cargo incular build --dist` sets it: what it makes never runs from its
    // source, and leaves out the 350 KB that read `Incular.toml`.
    #[cfg(not(target_os = "ios"))]
    if option_env!("INCULAR_PACKAGED").is_some() {
        return None;
    }
    #[cfg(not(target_os = "ios"))]
    match super::AppFiles::read(&source_directory()?) {
        Ok(Some(files)) if !files.is_empty() => return Some(cached(files.into_bundle())),
        Ok(_) => {}
        Err(error) => eprintln!("Incular: the app runs without its files: {error}"),
    }
    None
}

/// The files packaged with `executable`: in `incular_assets` beside it, in
/// `../Resources` of a macOS app bundle, or in `../share/<name>` as Linux
/// packages install data.
#[must_use]
pub fn open_packaged(executable: &Path) -> Option<impl AssetBundle + use<>> {
    // Installers link to the real file from a directory on `PATH`.
    let executable = executable.canonicalize().ok()?;
    let directory = executable.parent()?;
    let above = directory.parent().unwrap_or(directory);
    let name = executable.file_stem()?;
    [
        directory.to_path_buf(),
        above.join("Resources"),
        above.join("share").join(name),
    ]
    .into_iter()
    .map(|place| place.join(PACKAGE_DIRECTORY))
    .find(|place| place.join(INDEX_KEY).is_file())
    .map(|place| PackagedAssetBundle {
        files: DirectoryAssetBundle::new(&place),
        directory: place,
    })
}

/// The app's own directory under `cargo run`, and in debug builds also when
/// the program starts somewhere inside it.
#[cfg(not(target_os = "ios"))]
fn source_directory() -> Option<PathBuf> {
    let has_config = |directory: &PathBuf| directory.join("Incular.toml").is_file();
    let cargo = std::env::var_os("CARGO_MANIFEST_DIR").map(PathBuf::from);
    if let Some(directory) = cargo.filter(has_config) {
        return Some(directory);
    }
    // A shipped app must not take files from wherever it was started.
    if !cfg!(debug_assertions) {
        return None;
    }
    let current = std::env::current_dir().ok()?;
    current.ancestors().map(PathBuf::from).find(has_config)
}

/// A package's files on disk, which don't change while the app runs.
struct PackagedAssetBundle {
    files: DirectoryAssetBundle,
    directory: PathBuf,
}

impl AssetBundle for PackagedAssetBundle {
    fn load(&self, key: &str) -> Result<Arc<[u8]>, AssetError> {
        self.files.load(key)
    }

    /// Maps the file, so that only the parts of a font in use take memory.
    fn load_font(&self, key: &str) -> Result<FontBytes, AssetError> {
        let map = || {
            let file = std::fs::File::open(self.directory.join(key))?;
            // SAFETY: the installed app owns this file and never writes to
            // it. System fonts are mapped on the same terms.
            unsafe { memmap2::Mmap::map(&file) }
        };
        match map() {
            Ok(bytes) => Ok(FontBytes::from_shared(Arc::new(bytes))),
            Err(_) => self.load(key).map(Into::into),
        }
    }
}
