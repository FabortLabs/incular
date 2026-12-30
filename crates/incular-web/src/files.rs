//! The app's files on the page's server.
//!
//! The page names their directory in a `<meta name="incular-assets">`
//! element, relative to itself. The fonts and the files listed under
//! `[assets] preload` load before the app starts, everything else when the
//! app asks for it.

use std::{collections::HashMap, sync::Arc};

use incular_assets::{
    AssetBundle, AssetError, AssetLoadCallback, AssetManifestFormat, INDEX_KEY, resolve_url,
    set_app_asset_bundle, startup_keys,
};
use wasm_bindgen::{JsCast as _, JsValue};
use wasm_bindgen_futures::{JsFuture, future_to_promise, spawn_local};

/// Where the page keeps the app's files; `None` when it doesn't say.
pub(crate) fn directory() -> Option<String> {
    let document = crate::document()?;
    let element = document
        .query_selector("meta[name=\"incular-assets\"]")
        .ok()??;
    let mut directory = element.get_attribute("content")?;
    if !directory.ends_with('/') {
        directory.push('/');
    }
    let page = document.base_uri().ok()??;
    Some(resolve_url(&page, &directory))
}

/// Makes the files under `directory` the app's asset bundle and registers its
/// fonts. A file that can't be loaded is reported in the console, and the app
/// starts without it.
pub(crate) async fn load(directory: String) {
    let mut bundle = PageAssetBundle {
        directory,
        loaded: HashMap::new(),
    };
    // The browser starts every request at once.
    let index = bundle.request(INDEX_KEY);
    let manifest = bundle.request(AssetManifestFormat::WebJson.asset_key());
    let index = match received(index).await {
        Ok(index) => index,
        Err(error) => return warn(&bundle.url(INDEX_KEY), &error),
    };
    let keys = startup_keys(&index).unwrap_or_else(|error| {
        warn(&bundle.url(INDEX_KEY), &JsValue::from_str(&error));
        Vec::new()
    });
    let mut requests: Vec<_> = keys
        .into_iter()
        .map(|key| (bundle.request(&key), key))
        .collect();
    requests.push((
        manifest,
        AssetManifestFormat::WebJson.asset_key().to_owned(),
    ));
    bundle.loaded.insert(INDEX_KEY.to_owned(), index);
    for (request, key) in requests {
        match received(request).await {
            Ok(bytes) => {
                bundle.loaded.insert(key, bytes);
            }
            Err(error) => warn(&bundle.url(&key), &error),
        }
    }
    if set_app_asset_bundle(bundle) {
        incular_text::register_app_fonts();
    }
}

fn warn(url: &str, error: &JsValue) {
    let message = format!("Incular could not load the app's file {url}:");
    web_sys::console::error_2(&JsValue::from_str(&message), error);
}

struct PageAssetBundle {
    /// An absolute URL that ends with `/`.
    directory: String,
    loaded: HashMap<String, Arc<[u8]>>,
}

impl PageAssetBundle {
    fn url(&self, key: &str) -> String {
        // The other characters a URL can't have are encoded while resolving.
        let key = key.replace('%', "%25").replace('#', "%23");
        resolve_url(&self.directory, &key)
    }

    /// Starts to load `key`; [`received`] waits for it.
    fn request(&self, key: &str) -> js_sys::Promise {
        let url = self.url(key);
        future_to_promise(async move { fetch(&url).await.map(JsValue::from) })
    }
}

impl AssetBundle for PageAssetBundle {
    fn load(&self, key: &str) -> Result<Arc<[u8]>, AssetError> {
        self.loaded.get(key).cloned().ok_or_else(|| AssetError::Io {
            key: key.to_owned(),
            message: "a web page can't wait for a file; load it with `load_async` or \
                      `load_typed_async`, or list it in `preload` under [assets] in Incular.toml"
                .to_owned(),
        })
    }

    fn load_async(&self, key: &str, done: AssetLoadCallback) {
        if let Some(bytes) = self.loaded.get(key) {
            done(Ok(bytes.clone()));
            return;
        }
        let request = self.request(key);
        let key = key.to_owned();
        spawn_local(async move {
            done(received(request).await.map_err(|error| AssetError::Io {
                key,
                message: error.as_string().unwrap_or_else(|| format!("{error:?}")),
            }));
            crate::wake_host();
        });
    }
}

async fn received(request: js_sys::Promise) -> Result<Arc<[u8]>, JsValue> {
    let bytes: js_sys::Uint8Array = JsFuture::from(request).await?.dyn_into()?;
    Ok(bytes.to_vec().into())
}

/// The body of a successful GET of `url`.
pub(crate) async fn fetch(url: &str) -> Result<js_sys::Uint8Array, JsValue> {
    let window = web_sys::window().ok_or_else(|| JsValue::from_str("no window"))?;
    let response = JsFuture::from(window.fetch_with_str(url))
        .await?
        .dyn_into::<web_sys::Response>()?;
    if !response.ok() {
        return Err(JsValue::from_str(&format!("HTTP {}", response.status())));
    }
    let buffer = JsFuture::from(response.array_buffer()?).await?;
    Ok(js_sys::Uint8Array::new(&buffer))
}
