//! The files and fonts an app ships with, on every platform.
//!
//! `Incular.toml` lists them and `cargo incular` packages them in a directory
//! named [`PACKAGE_DIRECTORY`]. [`app_asset_bundle`] finds them again: beside
//! the executable on desktop and iOS, in the APK on Android, over HTTP on the
//! web, and in the source directory under `cargo run`.

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
mod packaged;
#[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
mod pattern;
#[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
mod source;

use std::sync::{Arc, OnceLock};

use serde::{Deserialize, Serialize};

use crate::{AssetBundle, CachingAssetBundle, FontBytes};
#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
pub use packaged::open_packaged;
#[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
pub use source::{AppFiles, AppFilesError, AssetsConfig, FontFiles, FontsConfig};

/// The directory of a package that holds the app's files, each under its key.
pub const PACKAGE_DIRECTORY: &str = "incular_assets";
/// The key of the list of fonts and preloaded files, which every package has.
pub const INDEX_KEY: &str = "IncularAssets.json";

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
struct Index {
    fonts: Vec<IndexedFamily>,
    /// Files a web app loads before it starts, besides the fonts.
    preload: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct IndexedFamily {
    family: String,
    files: Vec<String>,
}

/// The keys of the fonts and the preloaded files in a package's index, which
/// a host over the network loads before it starts the app.
///
/// # Errors
/// The parser's message when `bytes` is not an index.
pub fn startup_keys(bytes: &[u8]) -> Result<Vec<String>, String> {
    let index: Index = serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
    let mut keys = index.preload;
    keys.extend(index.fonts.into_iter().flat_map(|family| family.files));
    keys.sort_unstable();
    keys.dedup();
    Ok(keys)
}

static APP_BUNDLE: OnceLock<Option<Arc<dyn AssetBundle>>> = OnceLock::new();

/// The app's packaged files; `None` when it ships none. An asset widget
/// without another bundle reads this one.
#[must_use]
pub fn app_asset_bundle() -> Option<Arc<dyn AssetBundle>> {
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    let bundle = APP_BUNDLE.get_or_init(packaged::locate);
    // Only the host can reach the files there, and it sets them.
    #[cfg(any(target_arch = "wasm32", target_os = "android"))]
    let bundle = APP_BUNDLE.get()?;
    bundle.clone()
}

/// Sets the bundle of the app's files, for a host whose files are not in a
/// directory. Returns whether it took effect: the first bundle stays.
pub fn set_app_asset_bundle(bundle: impl AssetBundle) -> bool {
    APP_BUNDLE.set(Some(cached(bundle))).is_ok()
}

/// With one copy of the manifest and of parsed files.
fn cached(bundle: impl AssetBundle) -> Arc<dyn AssetBundle> {
    Arc::new(CachingAssetBundle::new(bundle))
}

/// A font file of the app, registered under the family `Incular.toml` gives.
#[derive(Clone)]
pub struct AppFont {
    pub family: Arc<str>,
    pub bytes: FontBytes,
}

/// The fonts in `[fonts]`, read once. Text engines register them by
/// themselves. A font that can't be read is reported and left out.
#[must_use]
pub fn app_fonts() -> &'static [AppFont] {
    static FONTS: OnceLock<Vec<AppFont>> = OnceLock::new();
    let Some(bundle) = app_asset_bundle() else {
        return &[];
    };
    FONTS.get_or_init(|| {
        let index = bundle
            .load(INDEX_KEY)
            .map_err(|error| error.to_string())
            .and_then(|bytes| {
                serde_json::from_slice::<Index>(&bytes).map_err(|error| error.to_string())
            });
        let index = index.unwrap_or_else(|error| {
            eprintln!("Incular: cannot read the list of the app's fonts: {error}");
            Index::default()
        });
        let mut fonts = Vec::new();
        for IndexedFamily { family, files } in index.fonts {
            let family = Arc::<str>::from(family);
            for file in files {
                match bundle.load_font(&file) {
                    Ok(bytes) => fonts.push(AppFont {
                        family: family.clone(),
                        bytes,
                    }),
                    Err(error) => eprintln!("Incular: the font {family:?} is missing: {error}"),
                }
            }
        }
        fonts
    })
}
