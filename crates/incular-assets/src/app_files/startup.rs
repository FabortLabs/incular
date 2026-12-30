//! What a host over the network loads before it starts the app.

use std::{collections::HashSet, sync::Arc};

use super::{Index, IndexedFamily};

/// The fonts and the `[assets] preload` files of an app, and which of them
/// have settled: arrived, or failed for good.
#[derive(Clone, Debug, Default)]
pub struct StartupFiles {
    preload: Vec<String>,
    /// In the order of `Incular.toml`.
    families: Vec<StartupFamily>,
    settled: HashSet<String>,
}

/// A font family and the keys of its files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupFamily {
    pub name: Arc<str>,
    pub keys: Vec<String>,
}

impl StartupFiles {
    /// Reads a package's index.
    ///
    /// # Errors
    /// The parser's message when `bytes` is not an index.
    pub fn from_index(bytes: &[u8]) -> Result<Self, String> {
        let index: Index = serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
        let families = index.fonts.into_iter();
        Ok(Self {
            preload: index.preload,
            families: families
                .map(|IndexedFamily { family, files }| StartupFamily {
                    name: family.into(),
                    keys: files,
                })
                .collect(),
            settled: HashSet::new(),
        })
    }

    /// Every file once.
    #[must_use]
    pub fn keys(&self) -> Vec<String> {
        let fonts = self.families.iter().flat_map(|family| &family.keys);
        let mut keys: Vec<String> = self.preload.iter().chain(fonts).cloned().collect();
        keys.sort_unstable();
        keys.dedup();
        keys
    }

    /// Whether the app must not start without `key`. The app reads preloaded
    /// files without waiting, while text can do with another font at first.
    #[must_use]
    pub fn is_required(&self, key: &str) -> bool {
        self.preload.iter().any(|preloaded| preloaded == key)
    }

    /// Notes that `key` has settled, and returns the families that have all
    /// their files by it.
    pub fn settle(&mut self, key: &str) -> Vec<StartupFamily> {
        if !self.settled.insert(key.to_owned()) {
            return Vec::new();
        }
        self.settled_families()
            .into_iter()
            .filter(|family| family.keys.iter().any(|file| file == key))
            .collect()
    }

    /// The families whose files have all settled. One that is used before it
    /// is whole would draw some of its weights with the wrong file.
    #[must_use]
    pub fn settled_families(&self) -> Vec<StartupFamily> {
        let families = self.families.iter();
        families
            .filter(|family| family.keys.iter().all(|key| self.settled.contains(key)))
            .cloned()
            .collect()
    }
}
