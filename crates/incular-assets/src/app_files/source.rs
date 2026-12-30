//! An app's files where its author keeps them: what `Incular.toml` lists,
//! for `cargo incular` to package and for `cargo run` to read in place.

use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    fmt,
    io::Read as _,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use incular_core::standard_message_codec::{MessageValue, StandardMessageCodec};
use serde::Deserialize;

use super::{
    INDEX_KEY, Index, IndexedFamily,
    pattern::{Pattern, pixel_ratio},
};
use crate::{AssetBundle, AssetError, AssetManifestFormat, DirectoryAssetBundle};

/// The app's configuration, beside its `Cargo.toml`.
const CONFIG_FILE: &str = "Incular.toml";
/// What ships when `[assets] include` doesn't say.
const DEFAULT_INCLUDE: &str = "assets";
const FONT_EXTENSIONS: [&str; 4] = ["ttf", "otf", "ttc", "otc"];
/// Characters that file names can't have on Windows or in an Android package.
const UNPORTABLE: [char; 8] = ['<', '>', ':', '"', '|', '?', '*', '\\'];

/// `[assets]` in `Incular.toml`: the files that ship with the app. Paths are
/// relative to `Incular.toml`; see the crate's README for the patterns.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct AssetsConfig {
    /// What to ship [default: everything in `assets/`, if there is one].
    pub include: Option<Vec<String>>,
    /// What to leave out of it.
    pub exclude: Vec<String>,
    /// What a web app loads before it starts, so that
    /// [`AssetBundle::load`] can return it there too.
    pub preload: Vec<String>,
}

/// The files of one font family in `[fonts]`: a path, or a list of them.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(
    untagged,
    expecting = "a font file like \"assets/fonts/Inter.ttf\", or a list of them"
)]
pub enum FontFiles {
    One(String),
    Many(Vec<String>),
}

impl FontFiles {
    fn patterns(&self) -> &[String] {
        match self {
            Self::One(path) => std::slice::from_ref(path),
            Self::Many(paths) => paths,
        }
    }
}

/// `[fonts]` in `Incular.toml`: the families in the order written, each with
/// its font files.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FontsConfig(Vec<(String, FontFiles)>);

impl<'de> Deserialize<'de> for FontsConfig {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // The parser sorts the families, but knows where each one stands.
        let families = BTreeMap::<toml::Spanned<String>, FontFiles>::deserialize(deserializer)?;
        let mut families: Vec<_> = families.into_iter().collect();
        families.sort_by_key(|(family, _)| family.span().start);
        let families = families.into_iter();
        Ok(Self(
            families
                .map(|(family, files)| (family.into_inner(), files))
                .collect(),
        ))
    }
}

/// Something in `[assets]` or `[fonts]` that can't ship as written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppFilesError(String);

impl fmt::Display for AppFilesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for AppFilesError {}

/// The files and fonts an app ships with.
#[derive(Clone, Debug, Default)]
pub struct AppFiles {
    directory: PathBuf,
    /// Paths relative to `directory`, with `/`. They are the asset keys.
    keys: BTreeSet<String>,
    index: Index,
    include: Vec<Pattern>,
    exclude: Vec<Pattern>,
}

impl AppFiles {
    /// Reads `directory/Incular.toml` and finds the files it lists. `None`
    /// without an `Incular.toml`.
    ///
    /// # Errors
    /// As [`Self::collect`], or when the file is not valid TOML.
    pub fn read(directory: &Path) -> Result<Option<Self>, AppFilesError> {
        /// The other sections are for `cargo incular`, which checks them.
        #[derive(Default, Deserialize)]
        #[serde(default)]
        struct Config {
            assets: AssetsConfig,
            fonts: FontsConfig,
        }

        let path = directory.join(CONFIG_FILE);
        let in_file =
            |error: &dyn fmt::Display| AppFilesError(format!("{}: {error}", path.display()));
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(in_file(&error)),
        };
        let config: Config = toml::from_str(&text).map_err(|error| in_file(&error))?;
        Self::collect(directory, &config.assets, &config.fonts)
            .map(Some)
            .map_err(|error| in_file(&error))
    }

    /// Finds the files that `assets` and `fonts` list in the app's directory.
    ///
    /// # Errors
    /// When a pattern leaves the directory or matches nothing, or a name
    /// can't be stored on every platform.
    pub fn collect(
        directory: &Path,
        assets: &AssetsConfig,
        fonts: &FontsConfig,
    ) -> Result<Self, AppFilesError> {
        let find = |key: &str, pattern: &Pattern| {
            pattern.find(directory).map_err(|error| {
                AppFilesError(format!(
                    "{key}: cannot list the files of {pattern}: {error}"
                ))
            })
        };
        let include = match &assets.include {
            Some(include) => patterns("assets.include", include)?,
            None => Pattern::parse(DEFAULT_INCLUDE).into_iter().collect(),
        };
        let exclude = patterns("assets.exclude", &assets.exclude)?;
        let mut keys = BTreeSet::new();
        for pattern in &include {
            let mut found = find("assets.include", pattern)?;
            if found.is_empty() && assets.include.is_some() {
                return Err(matches_nothing("assets.include", pattern, "file"));
            }
            keys.append(&mut found);
        }
        keys.retain(|key| !exclude.iter().any(|pattern| pattern.covers(key)));

        let mut index = Index::default();
        for (family, files) in &fonts.0 {
            let config_key = format!("fonts.{family:?}");
            let mut family_files = Vec::new();
            for pattern in patterns(&config_key, files.patterns())? {
                let mut found = find(&config_key, &pattern)?;
                found.retain(|key| is_font(key));
                if found.is_empty() {
                    let kind = ".ttf, .otf, .ttc or .otc file";
                    return Err(matches_nothing(&config_key, &pattern, kind));
                }
                family_files.extend(found);
            }
            if family.trim().is_empty() || family_files.is_empty() {
                return Err(AppFilesError(format!(
                    "{config_key} needs a family name and a font file"
                )));
            }
            for key in &family_files {
                check_font(&directory.join(key))
                    .map_err(|problem| AppFilesError(format!("{config_key}: {key:?} {problem}")))?;
            }
            keys.extend(family_files.iter().cloned());
            index.fonts.push(IndexedFamily {
                family: family.clone(),
                files: family_files,
            });
        }
        for pattern in patterns("assets.preload", &assets.preload)? {
            let before = index.preload.len();
            index
                .preload
                .extend(keys.iter().filter(|key| pattern.covers(key)).cloned());
            if index.preload.len() == before {
                return Err(matches_nothing("assets.preload", &pattern, "shipped file"));
            }
        }
        index.preload.sort_unstable();
        index.preload.dedup();
        check_names(&keys)?;
        Ok(Self {
            directory: directory.to_path_buf(),
            keys,
            index,
            include,
            exclude,
        })
    }

    /// Whether the app ships no files.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// The asset keys, sorted: each file's path relative to `Incular.toml`,
    /// like `assets/logo.png`.
    pub fn keys(&self) -> impl ExactSizeIterator<Item = &str> {
        self.keys.iter().map(String::as_str)
    }

    /// The font families and the keys of their files.
    pub fn fonts(&self) -> impl ExactSizeIterator<Item = (&str, &[String])> {
        self.index
            .fonts
            .iter()
            .map(|family| (family.family.as_str(), family.files.as_slice()))
    }

    /// Where the file behind `key` is.
    #[must_use]
    pub fn path(&self, key: &str) -> PathBuf {
        self.directory.join(key)
    }

    /// What a package holds besides the files, by key: the index of fonts and
    /// the manifest of resolution variants in `format`.
    #[must_use]
    pub fn metadata(&self, format: AssetManifestFormat) -> [(&'static str, Vec<u8>); 2] {
        [
            (INDEX_KEY, self.index()),
            (format.asset_key(), encode_manifest(&self.keys, format)),
        ]
    }

    fn index(&self) -> Vec<u8> {
        serde_json::to_vec(&self.index).expect("lists of strings are JSON")
    }

    /// A bundle that reads the files in place, as `cargo run` does. It has
    /// exactly what a package would, so a wrong name fails here first.
    #[must_use]
    pub fn into_bundle(self) -> impl AssetBundle {
        SourceAssetBundle {
            storage: DirectoryAssetBundle::new(&self.directory),
            files: self,
            reported: Mutex::default(),
        }
    }

    /// Whether the app ships `key`, also when the file came after the app
    /// started.
    fn ships(&self, key: &str) -> bool {
        self.keys.contains(key) || (self.lists(key) && exists_by_name(&self.directory, key))
    }

    fn lists(&self, key: &str) -> bool {
        !key.split('/').any(|name| name.starts_with('.'))
            && self.include.iter().any(|pattern| pattern.covers(key))
            && !self.exclude.iter().any(|pattern| pattern.covers(key))
    }
}

struct SourceAssetBundle {
    files: AppFiles,
    storage: DirectoryAssetBundle,
    reported: Mutex<HashSet<String>>,
}

impl SourceAssetBundle {
    /// Tells the author, once a key, why the app has no such file.
    fn report_missing(&self, key: &str) {
        let first = self
            .reported
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key.to_owned());
        if !first {
            return;
        }
        let similar = self
            .files
            .keys()
            .find(|shipped| shipped.to_lowercase() == key.to_lowercase());
        let reason = if let Some(similar) = similar {
            format!("the file is {similar:?}, and names are case-sensitive in a package")
        } else if self.files.path(key).is_file() && self.files.lists(key) {
            // A Mac finds a file by any Unicode form of its name.
            "its name on disk has the same letters in another Unicode form, and a package tells \
             them apart; copy the name from `cargo incular assets`"
                .to_owned()
        } else if self.files.path(key).is_file() {
            format!("add it to `include` under [assets] in {CONFIG_FILE}")
        } else {
            format!(
                "there is no such file in {}",
                self.files.directory.display()
            )
        };
        eprintln!("Incular: the app doesn't ship {key:?}: {reason}");
    }
}

impl AssetBundle for SourceAssetBundle {
    fn load(&self, key: &str) -> Result<Arc<[u8]>, AssetError> {
        if key == INDEX_KEY {
            return Ok(self.files.index().into());
        }
        for format in [AssetManifestFormat::Binary, AssetManifestFormat::WebJson] {
            if key == format.asset_key() {
                return Ok(encode_manifest(&self.files.keys, format).into());
            }
        }
        if self.files.ships(key) {
            return self.storage.load(key);
        }
        self.report_missing(key);
        Err(AssetError::NotFound(key.to_owned()))
    }
}

fn patterns(config_key: &str, texts: &[String]) -> Result<Vec<Pattern>, AppFilesError> {
    texts
        .iter()
        .map(|text| {
            Pattern::parse(text).ok_or_else(|| {
                AppFilesError(format!(
                    "{config_key}: {text:?} is not a path inside the app's directory; write it \
                     like \"assets/images\" or \"assets/**/*.png\""
                ))
            })
        })
        .collect()
}

fn matches_nothing(config_key: &str, pattern: &Pattern, kind: &str) -> AppFilesError {
    AppFilesError(format!("{config_key}: {pattern} matches no {kind}"))
}

fn is_font(key: &str) -> bool {
    Path::new(key)
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            FONT_EXTENSIONS
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
        })
}

/// A package is read on systems with other rules for names than the one it is
/// built on.
fn check_names(keys: &BTreeSet<String>) -> Result<(), AppFilesError> {
    let mut lowercase = BTreeMap::new();
    for key in keys {
        // U+FFFD stands for what is not Unicode in the name on disk.
        if key.contains(UNPORTABLE)
            || key.contains(char::is_control)
            || key.contains(char::REPLACEMENT_CHARACTER)
            || key.split('/').any(|name| name.ends_with(['.', ' ']))
            || key.split('/').any(is_device)
        {
            return Err(AppFilesError(format!(
                "{key:?} can't have that name on every platform; rename the file"
            )));
        }
        if key.to_ascii_lowercase().ends_with(".gz") {
            return Err(AppFilesError(format!(
                "{key:?}: Android's build tools unpack .gz files and drop the ending from their \
                 names; give the file another ending"
            )));
        }
        if let Some(other) = lowercase.insert(key.to_lowercase(), key) {
            return Err(AppFilesError(format!(
                "{other:?} and {key:?} differ only in case, which Windows and macOS don't tell \
                 apart; rename one"
            )));
        }
    }
    Ok(())
}

/// Names Windows keeps for devices, with any ending.
fn is_device(name: &str) -> bool {
    let name = name.split('.').next().unwrap_or(name).trim_end();
    let name = name.to_ascii_uppercase();
    matches!(&*name, "CON" | "PRN" | "AUX" | "NUL")
        || ["COM", "LPT"].iter().any(|device| {
            name.strip_prefix(device).is_some_and(|number| {
                number.len() == 1 && number.bytes().all(|byte| byte.is_ascii_digit())
            })
        })
}

/// Why the text engine can't use the file, going by how it starts.
fn check_font(path: &Path) -> Result<(), String> {
    let mut start = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(4).read_to_end(&mut start))
        .map_err(|error| format!("can't be read: {error}"))?;
    super::font_problem(&start).map_or(Ok(()), |problem| Err(problem.to_owned()))
}

/// Whether `directory` has `key` by its exact name, also where the file
/// system ignores case.
fn exists_by_name(directory: &Path, key: &str) -> bool {
    let mut directory = directory.to_path_buf();
    key.split('/').all(|name| {
        let found = std::fs::read_dir(&directory).is_ok_and(|entries| {
            entries
                .filter_map(Result::ok)
                .any(|entry| entry.file_name() == name)
        });
        directory.push(name);
        found
    }) && directory.is_file()
}

/// The logical key and pixel ratio of a resolution variant:
/// `images/2.0x/logo.png` is `images/logo.png` at 2.
fn variant(key: &str) -> Option<(String, f64)> {
    let (directory, name) = key.rsplit_once('/')?;
    let (parent, ratio) = directory
        .rsplit_once('/')
        .map_or(("", directory), |(parent, ratio)| (parent, ratio));
    let ratio = pixel_ratio(ratio)?;
    let separator = if parent.is_empty() { "" } else { "/" };
    Some((format!("{parent}{separator}{name}"), ratio))
}

/// The bytes [`AssetManifest`](crate::AssetManifest) reads.
fn encode_manifest(keys: &BTreeSet<String>, format: AssetManifestFormat) -> Vec<u8> {
    let mut assets: BTreeMap<String, Vec<(Option<f64>, &str)>> = BTreeMap::new();
    for key in keys {
        let (logical, ratio) = match variant(key) {
            Some((logical, ratio)) => (logical, Some(ratio)),
            None => (key.clone(), None),
        };
        assets.entry(logical).or_default().push((ratio, key));
    }
    let text = |text: &str| MessageValue::String(text.to_owned());
    let rows = assets
        .into_iter()
        .map(|(logical, mut variants)| {
            // The main file comes first, then the variants by ratio.
            variants
                .sort_by(|(a, _), (b, _)| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            let variants = variants
                .into_iter()
                .map(|(ratio, key)| {
                    let mut fields = vec![(text("asset"), text(key))];
                    fields.extend(ratio.map(|ratio| (text("dpr"), MessageValue::Float(ratio))));
                    MessageValue::Map(fields)
                })
                .collect();
            (text(&logical), MessageValue::List(variants))
        })
        .collect();
    let bytes = StandardMessageCodec::encode_message(&MessageValue::Map(rows))
        .expect("a manifest is a map of short strings")
        .expect("a map is not null");
    match format {
        AssetManifestFormat::Binary => bytes,
        AssetManifestFormat::WebJson => format!("\"{}\"", STANDARD.encode(bytes)).into_bytes(),
    }
}
