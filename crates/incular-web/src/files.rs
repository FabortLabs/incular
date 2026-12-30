//! The app's files on the page's server.
//!
//! The page names their directory in a `<meta name="incular-assets">`
//! element, relative to itself. The fonts and the files listed under
//! `[assets] preload` load before the app starts, everything else when the
//! app asks for it.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use incular_assets::{
    AppFont, AssetBundle, AssetError, AssetLoadCallback, AssetManifestFormat, INDEX_KEY,
    font_families, font_problem, resolve_url, set_app_asset_bundle, startup_keys,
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

/// How long the app waits for its fonts and preloaded files.
const START_LIMIT: Duration = Duration::from_secs(3);

/// Makes the files under `directory` the app's asset bundle and registers its
/// fonts. A file that can't be loaded is reported in the console, and the app
/// starts without it. A slow one doesn't hold the app back for longer than
/// [`START_LIMIT`]: text is laid out again when a late font arrives.
pub(crate) async fn load(directory: String) {
    let startup = Rc::new(Startup {
        bundle: PageAssetBundle {
            directory,
            loaded: Arc::default(),
        },
        fonts: RefCell::default(),
        started: Cell::new(false),
    });
    let loading = startup.clone();
    let loading = future_to_promise(async move {
        loading.load().await;
        Ok(JsValue::UNDEFINED)
    });
    let limit = future_to_promise(async {
        incular_runtime::sleep(START_LIMIT).await;
        Ok(JsValue::UNDEFINED)
    });
    // Neither of the two fails.
    let _ = JsFuture::from(js_sys::Promise::race(&js_sys::Array::of2(&loading, &limit))).await;
    startup.start();
}

/// The files that an app loads before it starts.
struct Startup {
    bundle: PageAssetBundle,
    /// The family and the key of each font, in the order of `Incular.toml`.
    fonts: RefCell<Vec<(Arc<str>, String)>>,
    started: Cell<bool>,
}

impl Startup {
    /// Loads all of them, at once as far as the browser does.
    async fn load(self: Rc<Self>) {
        let manifest = AssetManifestFormat::WebJson.asset_key();
        let mut requests = vec![(manifest.to_owned(), self.bundle.request(manifest))];
        let mut index = received(self.bundle.request(INDEX_KEY)).await;
        if index.is_err() {
            // Without it the app has no fonts, so one failure isn't enough.
            index = received(self.bundle.request(INDEX_KEY)).await;
        }
        match index {
            Ok(index) => {
                let read = font_families(&index)
                    .and_then(|families| Ok((families, startup_keys(&index)?)));
                match read {
                    Ok((families, keys)) => {
                        let fonts = families.into_iter().flat_map(|(family, files)| {
                            let family = Arc::<str>::from(family);
                            files.into_iter().map(move |file| (family.clone(), file))
                        });
                        self.fonts.replace(fonts.collect());
                        requests.extend(keys.into_iter().map(|key| {
                            let request = self.bundle.request(&key);
                            (key, request)
                        }));
                    }
                    Err(error) => warn(&self.bundle.url(INDEX_KEY), &JsValue::from_str(&error)),
                }
                self.bundle.loaded().insert(INDEX_KEY.to_owned(), index);
            }
            Err(error) => warn(&self.bundle.url(INDEX_KEY), &error),
        }
        let loads = requests.into_iter().map(|(key, request)| {
            let startup = self.clone();
            future_to_promise(async move {
                match received(request).await {
                    Ok(bytes) => startup.arrived(key, bytes),
                    Err(error) => warn(&startup.bundle.url(&key), &error),
                }
                Ok(JsValue::UNDEFINED)
            })
        });
        let loads: js_sys::Array = loads.collect();
        let _ = JsFuture::from(js_sys::Promise::all(&loads)).await;
    }

    fn arrived(&self, key: String, bytes: Arc<[u8]>) {
        self.bundle.loaded().insert(key.clone(), bytes);
        if self.started.get() {
            for (family, _) in self.fonts.borrow().iter().filter(|(_, file)| *file == key) {
                self.register(family, &key);
            }
            crate::wake_host();
        }
    }

    /// Registers what has arrived, and gives the app its files.
    fn start(&self) {
        self.started.set(true);
        let fonts = self.fonts.borrow();
        // The first font a page registers is the one for text without a family.
        // An app that brings that family itself gets its own files, not those
        // that Incular comes with: engines would mix the two.
        let (default, others): (Vec<_>, Vec<_>) = fonts
            .iter()
            .partition(|(family, _)| family.eq_ignore_ascii_case(crate::DEFAULT_FONT_FAMILY));
        let mut replaced = false;
        for (family, key) in default {
            replaced |= self.register(family, key);
        }
        if !replaced {
            crate::register_default_font();
        }
        for (family, key) in others {
            self.register(family, key);
        }
        // The page is the only one who sets it.
        let _ = set_app_asset_bundle(self.bundle.clone());
    }

    /// Registers the font when it is there, and returns whether it was.
    fn register(&self, family: &Arc<str>, key: &str) -> bool {
        let Some(bytes) = self.bundle.loaded().get(key).cloned() else {
            return false;
        };
        if let Some(problem) = font_problem(&bytes) {
            // Some servers answer with a page for files they don't have.
            warn(
                &self.bundle.url(key),
                &JsValue::from_str(&format!("it {problem}")),
            );
            return false;
        }
        incular_text::register_app_font(AppFont {
            family: family.clone(),
            bytes: bytes.into(),
        });
        true
    }
}

fn warn(url: &str, error: &JsValue) {
    let message = format!("Incular could not load the app's file {url}:");
    web_sys::console::error_2(&JsValue::from_str(&message), error);
}

type Loaded = HashMap<String, Arc<[u8]>>;

#[derive(Clone)]
struct PageAssetBundle {
    /// An absolute URL that ends with `/`.
    directory: String,
    loaded: Arc<Mutex<Loaded>>,
}

impl PageAssetBundle {
    fn loaded(&self) -> MutexGuard<'_, Loaded> {
        self.loaded.lock().unwrap_or_else(PoisonError::into_inner)
    }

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
        self.loaded()
            .get(key)
            .cloned()
            .ok_or_else(|| AssetError::Io {
                key: key.to_owned(),
                message: "a web page can't wait for a file; load it with `load_async` or \
                      `load_typed_async`, or list it in `preload` under [assets] in Incular.toml"
                    .to_owned(),
            })
    }

    fn load_async(&self, key: &str, done: AssetLoadCallback) {
        let loaded = self.loaded().get(key).cloned();
        if let Some(bytes) = loaded {
            done(Ok(bytes));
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
