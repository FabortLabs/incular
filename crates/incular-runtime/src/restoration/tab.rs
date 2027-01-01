//! Restoration for browser tabs, which share one `localStorage`.

use std::{path::PathBuf, sync::Arc};

use super::{RestorationStore, RestorationStoreError};

/// Keeps a snapshot for each tab, and the latest of all tabs for new ones.
///
/// A tab restores its own state when it reloads, whatever other tabs did in
/// the meantime. A new tab continues where the last change in any tab left
/// off, and is on its own from then on.
pub(super) struct TabRestorationStore {
    tab: Arc<dyn RestorationStore>,
    latest: Arc<dyn RestorationStore>,
}

impl TabRestorationStore {
    pub(super) fn new(tab: Arc<dyn RestorationStore>, latest: Arc<dyn RestorationStore>) -> Self {
        Self { tab, latest }
    }
}

impl RestorationStore for TabRestorationStore {
    fn load(&self) -> Result<Option<Vec<u8>>, RestorationStoreError> {
        if let Some(bytes) = self.tab.load()? {
            return Ok(Some(bytes).filter(|bytes| !bytes.is_empty()));
        }
        let latest = self.latest.load()?;
        // The tab may reload before it saves anything, so what it starts with
        // is its own from here. Empty stands for a start without a snapshot.
        // If this fails, the tab's first save makes up for it.
        let _ = self.tab.save(latest.as_deref().unwrap_or_default());
        Ok(latest)
    }

    fn save(&self, bytes: &[u8]) -> Result<(), RestorationStoreError> {
        self.tab.save(bytes)?;
        self.latest.save(bytes)
    }

    fn remove(&self) -> Result<(), RestorationStoreError> {
        self.tab.remove()?;
        self.latest.remove()
    }

    fn location(&self) -> Option<PathBuf> {
        self.latest.location()
    }
}

/// The tab's `sessionStorage`, which reloading and reopening the tab keep and
/// closing it clears.
#[cfg(target_arch = "wasm32")]
pub(super) struct SessionStorage {
    pub(super) key: String,
}

#[cfg(target_arch = "wasm32")]
impl SessionStorage {
    fn storage() -> Result<web_sys::Storage, RestorationStoreError> {
        web_sys::window()
            .and_then(|window| window.session_storage().ok().flatten())
            .ok_or_else(|| RestorationStoreError::new("sessionStorage is unavailable"))
    }
}

#[cfg(target_arch = "wasm32")]
impl RestorationStore for SessionStorage {
    fn load(&self) -> Result<Option<Vec<u8>>, RestorationStoreError> {
        Ok(Self::storage()?
            .get_item(&self.key)
            .map_err(super::storage_error)?
            .map(String::into_bytes))
    }

    fn save(&self, bytes: &[u8]) -> Result<(), RestorationStoreError> {
        let text = std::str::from_utf8(bytes)
            .map_err(|_| RestorationStoreError::new("restoration snapshot is not UTF-8"))?;
        Self::storage()?
            .set_item(&self.key, text)
            .map_err(super::storage_error)
    }

    fn remove(&self) -> Result<(), RestorationStoreError> {
        Self::storage()?
            .remove_item(&self.key)
            .map_err(super::storage_error)
    }
}

#[cfg(test)]
#[path = "../../tests/unit/tab_restoration.rs"]
mod tests;
