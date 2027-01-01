//! The fallback application bundle used by unscoped asset consumers.

use std::{
    cell::RefCell,
    sync::{Arc, OnceLock},
};

use crate::{AssetBundle, CachingAssetBundle, MemoryAssetBundle, app_asset_bundle};

thread_local! {
    static OVERRIDE: RefCell<Option<Arc<dyn AssetBundle>>> = const { RefCell::new(None) };
}

/// The root component bundle for this UI thread: the one set with
/// [`replace_root_asset_bundle`], else the files the app ships with, else an
/// empty, cached bundle.
#[must_use]
pub fn root_asset_bundle() -> Arc<dyn AssetBundle> {
    static EMPTY_ROOT: OnceLock<Arc<dyn AssetBundle>> = OnceLock::new();
    configured_root_asset_bundle().unwrap_or_else(|| {
        EMPTY_ROOT
            .get_or_init(|| Arc::new(CachingAssetBundle::new(MemoryAssetBundle::new())))
            .clone()
    })
}

/// The root bundle without the empty fallback. File adapters can use this to
/// preserve their behavior in an app that ships no files.
#[must_use]
pub fn configured_root_asset_bundle() -> Option<Arc<dyn AssetBundle>> {
    replaced_root_asset_bundle().or_else(app_asset_bundle)
}

/// The bundle [`replace_root_asset_bundle`] set on this thread.
pub(crate) fn replaced_root_asset_bundle() -> Option<Arc<dyn AssetBundle>> {
    OVERRIDE.with(|slot| slot.borrow().clone())
}

/// Sets or clears the root bundle override, returning the previous override.
/// Configure it before mounting the application. Already-retained consumers
/// see the new root on their next build, not during a layout pass.
pub fn replace_root_asset_bundle(
    replacement: Option<Arc<dyn AssetBundle>>,
) -> Option<Arc<dyn AssetBundle>> {
    OVERRIDE.with(|slot| std::mem::replace(&mut *slot.borrow_mut(), replacement))
}
