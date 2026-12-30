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
    StartupFamily, StartupFiles, font_problem, resolve_url, set_app_asset_bundle,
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

/// How long the app waits for its fonts.
const FONT_LIMIT: Duration = Duration::from_secs(3);

/// Makes the files under `directory` the app's asset bundle and registers its
/// fonts. A file that can't be loaded is reported in the console, and the app
/// starts without it. It waits for the files it preloads however long they
/// take, but for fonts no longer than [`FONT_LIMIT`]: text is laid out again
/// when a late family arrives.
pub(crate) async fn load(directory: String) {
    let limit = future_to_promise(async {
        incular_runtime::sleep(FONT_LIMIT).await;
        Ok(JsValue::UNDEFINED)
    });
    let loader = Rc::new(Loader {
        bundle: PageAssetBundle {
            directory,
            loaded: Arc::default(),
        },
        files: RefCell::default(),
        started: Cell::new(false),
    });
    let (required, fonts) = loader.clone().request_all().await;
    let all = |promises: js_sys::Array| js_sys::Promise::all(&promises);
    // None of these fails.
    let _ = JsFuture::from(all(required)).await;
    let fonts = js_sys::Array::of2(&all(fonts), &limit);
    let _ = JsFuture::from(js_sys::Promise::race(&fonts)).await;
    loader.start();
}

struct Loader {
    bundle: PageAssetBundle,
    files: RefCell<StartupFiles>,
    started: Cell<bool>,
}

impl Loader {
    /// Starts to load every file the app starts with, and returns when each
    /// has settled: those it can't start without, and its fonts.
    async fn request_all(self: Rc<Self>) -> (js_sys::Array, js_sys::Array) {
        let manifest = AssetManifestFormat::WebJson.asset_key();
        let (required, fonts) = (js_sys::Array::new(), js_sys::Array::new());
        required.push(&self.clone().settled(manifest.to_owned()));
        let mut index = received(self.bundle.request(INDEX_KEY)).await;
        if index.is_err() {
            // Without it the app has no fonts, so one failure isn't enough.
            index = received(self.bundle.request(INDEX_KEY)).await;
        }
        let files = index.and_then(|index| {
            let files = StartupFiles::from_index(&index);
            self.bundle.loaded().insert(INDEX_KEY.to_owned(), index);
            files.map_err(|error| JsValue::from_str(&error))
        });
        match files {
            Ok(files) => {
                let keys = files.keys();
                self.files.replace(files);
                for key in keys {
                    let group = if self.files.borrow().is_required(&key) {
                        &required
                    } else {
                        &fonts
                    };
                    group.push(&self.clone().settled(key));
                }
            }
            Err(error) => warn(&self.bundle.url(INDEX_KEY), &error),
        }
        (required, fonts)
    }

    /// Loads `key`, and is fulfilled once it arrived or failed.
    fn settled(self: Rc<Self>, key: String) -> js_sys::Promise {
        let request = self.bundle.request(&key);
        future_to_promise(async move {
            match received(request).await {
                Ok(bytes) => {
                    self.bundle.loaded().insert(key.clone(), bytes);
                }
                Err(error) => warn(&self.bundle.url(&key), &error),
            }
            let families = self.files.borrow_mut().settle(&key);
            if self.started.get() && !families.is_empty() {
                for family in families {
                    self.register(&family);
                }
                crate::wake_host();
            }
            Ok(JsValue::UNDEFINED)
        })
    }

    /// Registers the families that are ready, and gives the app its files.
    fn start(&self) {
        self.started.set(true);
        // The first font a page registers is the one for text without a family.
        let (own, others): (Vec<_>, Vec<_>) = self
            .files
            .borrow()
            .settled_families()
            .into_iter()
            .partition(|family| family.name.eq_ignore_ascii_case(crate::DEFAULT_FONT_FAMILY));
        // An app that brings that family gets its own files, now or when they
        // arrive.
        let registered = own.iter().filter(|family| self.register(family)).count();
        if registered == 0 {
            crate::register_default_font();
        }
        for family in &others {
            self.register(family);
        }
        // The page is the only one who sets it.
        let _ = set_app_asset_bundle(self.bundle.clone());
    }

    /// Registers the files of `family` that arrived, and returns whether there
    /// was one.
    fn register(&self, family: &StartupFamily) -> bool {
        let mut registered = false;
        for key in &family.keys {
            let Some(bytes) = self.bundle.loaded().get(key).cloned() else {
                continue;
            };
            if let Some(problem) = font_problem(&bytes) {
                // Some servers answer with a page for files they don't have.
                let problem = format!("it {problem}");
                warn(&self.bundle.url(key), &JsValue::from_str(&problem));
                continue;
            }
            incular_text::register_app_font(AppFont {
                family: family.name.clone(),
                bytes: bytes.into(),
            });
            registered = true;
        }
        registered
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
