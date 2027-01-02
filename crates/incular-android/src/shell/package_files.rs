//! The app's files inside its APK, read through `AAssetManager`.

use std::{
    ffi::{CString, c_int},
    ptr::NonNull,
    sync::Arc,
};

use incular_assets::{
    AssetBundle, AssetError, FontBytes, INDEX_KEY, PACKAGE_DIRECTORY, set_app_asset_bundle,
};
use jni_sys::{JNIEnv, jobject};

/// Makes the files that `cargo incular` packaged the app's asset bundle. An
/// app without any gets none.
///
/// # Safety
///
/// `env` is the calling thread's environment and `context` a live reference
/// to a `Context`.
pub(super) unsafe fn install(env: *mut JNIEnv, context: jobject) {
    // SAFETY: guaranteed by the caller.
    let Some(manager) = (unsafe { asset_manager(env, context) }) else {
        eprintln!("Incular: cannot reach the app's files");
        return;
    };
    let bundle = ApkAssetBundle { manager };
    if bundle.open(INDEX_KEY).is_ok() {
        set_app_asset_bundle(bundle);
    }
}

/// `context.getAssets()`, kept for the life of the process.
///
/// # Safety
///
/// As [`install`].
unsafe fn asset_manager(
    env: *mut JNIEnv,
    context: jobject,
) -> Option<NonNull<ndk_sys::AAssetManager>> {
    // SAFETY: the caller's references are live, every function comes from the
    // env's own table, and the signature is the one `Context.getAssets` has.
    // The global reference keeps the Java object that owns the native manager.
    unsafe {
        let table = &**env;
        let class = (table.GetObjectClass?)(env, context);
        let method = (table.GetMethodID?)(
            env,
            class,
            c"getAssets".as_ptr(),
            c"()Landroid/content/res/AssetManager;".as_ptr(),
        );
        if method.is_null() {
            return None;
        }
        let assets = (table.CallObjectMethodA?)(env, context, method, std::ptr::null());
        if assets.is_null() {
            return None;
        }
        let assets = (table.NewGlobalRef?)(env, assets);
        NonNull::new(ndk_sys::AAssetManager_fromJava(env, assets))
    }
}

struct ApkAssetBundle {
    manager: NonNull<ndk_sys::AAssetManager>,
}

// SAFETY: the NDK documents `AAssetManager` as safe to share between threads,
// and it lives as long as the process.
unsafe impl Send for ApkAssetBundle {}
// SAFETY: as above.
unsafe impl Sync for ApkAssetBundle {}

impl ApkAssetBundle {
    fn open(&self, key: &str) -> Result<ApkFile, AssetError> {
        let missing = || AssetError::NotFound(key.to_owned());
        let path = CString::new(format!("{PACKAGE_DIRECTORY}/{key}")).map_err(|_| missing())?;
        // SAFETY: the manager is live and `path` outlives the call.
        let asset = unsafe {
            ndk_sys::AAssetManager_open(
                self.manager.as_ptr(),
                path.as_ptr(),
                ndk_sys::AASSET_MODE_BUFFER as c_int,
            )
        };
        let asset = NonNull::new(asset).ok_or_else(missing)?;
        // SAFETY: `asset` was just opened. The buffer is the mapped APK, or a
        // decompressed copy the asset owns, and holds `length` bytes.
        let (length, buffer) = unsafe {
            (
                ndk_sys::AAsset_getLength64(asset.as_ptr()),
                ndk_sys::AAsset_getBuffer(asset.as_ptr()),
            )
        };
        let file = ApkFile {
            asset,
            buffer: buffer.cast(),
            length: usize::try_from(length).unwrap_or_default(),
        };
        if file.buffer.is_null() && file.length > 0 {
            return Err(AssetError::Io {
                key: key.to_owned(),
                message: "the package can't be read".to_owned(),
            });
        }
        Ok(file)
    }
}

impl AssetBundle for ApkAssetBundle {
    fn load(&self, key: &str) -> Result<Arc<[u8]>, AssetError> {
        self.open(key).map(|file| Arc::from(file.as_ref()))
    }

    /// `cargo incular` stores fonts uncompressed, so this maps them.
    fn load_font(&self, key: &str) -> Result<FontBytes, AssetError> {
        self.open(key)
            .map(|file| FontBytes::from_shared(Arc::new(file)))
    }
}

/// An open file and its contents.
struct ApkFile {
    asset: NonNull<ndk_sys::AAsset>,
    /// Null for an empty file.
    buffer: *const u8,
    length: usize,
}

// SAFETY: after `ApkAssetBundle::open` the asset is only read through its
// buffer, which never changes, until the last owner closes it.
unsafe impl Send for ApkFile {}
// SAFETY: as above.
unsafe impl Sync for ApkFile {}

impl AsRef<[u8]> for ApkFile {
    fn as_ref(&self) -> &[u8] {
        if self.buffer.is_null() {
            return &[];
        }
        // SAFETY: the asset is open and its buffer holds `length` bytes.
        unsafe { std::slice::from_raw_parts(self.buffer, self.length) }
    }
}

impl Drop for ApkFile {
    fn drop(&mut self) {
        // SAFETY: `asset` was opened by `ApkAssetBundle::open` and nothing
        // borrows its buffer any more.
        unsafe { ndk_sys::AAsset_close(self.asset.as_ptr()) };
    }
}
