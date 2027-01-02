//! Background tasks of the page. While it is open, it runs them itself. After
//! it was closed, a browser that can starts the app again in a service worker,
//! which has no window; see `background.js`.

use crate::permissions::js_error;
use incular_core::time::UNIX_EPOCH;
use incular_platform::{
    CapabilitySupport,
    background::{
        self, BackgroundHost, Capabilities, Clock, Conditions, TaskLock, Waiting, install_host,
    },
    device::{DeviceError, DeviceFuture, DeviceReply},
};
use std::future::Future;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{future_to_promise, spawn_local};

#[wasm_bindgen(module = "/src/background.js")]
extern "C" {
    fn in_worker() -> bool;

    fn can_start() -> bool;

    #[wasm_bindgen(catch)]
    async fn load() -> Result<JsValue, JsValue>;

    #[wasm_bindgen(catch)]
    async fn save(task: &str, record: Option<String>) -> Result<(), JsValue>;

    #[wasm_bindgen(catch)]
    async fn lock(task: &str) -> Result<JsValue, JsValue>;

    fn unlock(id: f64);

    #[wasm_bindgen(catch)]
    async fn arrange(due: Vec<f64>, every: f64) -> Result<(), JsValue>;

    #[wasm_bindgen(catch)]
    async fn wait_for_network() -> Result<(), JsValue>;

    fn watch(check: &Closure<dyn Fn()>);

    fn serve(run: &Closure<dyn Fn() -> js_sys::Promise>);
}

/// Whether the browser started the app in a service worker, only for its
/// tasks.
pub(crate) fn is_in_worker() -> bool {
    in_worker()
}

/// For the page.
pub(crate) fn install() {
    install_host(
        capabilities(CapabilitySupport::from_supported(can_start())),
        Clock::App,
        WebBackground,
    );
    let check = Closure::new(background::check);
    watch(&check);
    // The page listens until it closes.
    check.forget();
}

/// For the service worker, which hears from the browser when to run tasks.
pub(crate) fn install_in_worker() {
    install_host(
        capabilities(CapabilitySupport::Supported).finish(CapabilitySupport::Unsupported),
        Clock::System,
        WebBackground,
    );
    let run = Closure::new(|| {
        let ended = background::run_due();
        future_to_promise(async move {
            ended
                .await
                .map(|()| JsValue::UNDEFINED)
                .map_err(|error| js_sys::Error::new(&error.to_string()).into())
        })
    });
    serve(&run);
    // The worker calls it for each event until the browser ends it.
    run.forget();
}

/// Only Chromium tells pages of a charger, and not workers.
fn capabilities(closed: CapabilitySupport) -> Capabilities {
    Capabilities::new(CapabilitySupport::Supported)
        .closed(closed)
        .charging(CapabilitySupport::Unsupported)
}

struct WebBackground;

impl BackgroundHost for WebBackground {
    fn load(&self) -> DeviceFuture<Vec<String>> {
        answer(async {
            let records: js_sys::Array = load().await?.unchecked_into();
            Ok(records.iter().filter_map(|it| it.as_string()).collect())
        })
    }

    fn save(&self, name: &str, record: Option<String>) -> DeviceFuture<()> {
        let name = name.to_owned();
        answer(async move { save(&name, record).await })
    }

    fn lock(&self, name: &str) -> DeviceFuture<Option<TaskLock>> {
        let name = name.to_owned();
        answer(async move {
            let id = lock(&name).await?.as_f64().filter(|id| *id != 0.0);
            Ok(id.map(|id| Box::new(PageLock(id)) as TaskLock))
        })
    }

    fn conditions(&self) -> Conditions {
        let network = is_online();
        if !network {
            // Something waits for it, maybe for longer than the page is open.
            start(wait_for_network());
        }
        Conditions {
            network,
            charging: false,
        }
    }

    fn arrange(&self, tasks: &[Waiting]) -> Result<(), DeviceError> {
        let due = tasks
            .iter()
            .filter(|task| task.schedule.network)
            .map(|task| {
                let due = task.due.duration_since(UNIX_EPOCH).unwrap_or_default();
                due.as_millis() as f64
            })
            .collect();
        let every = tasks.iter().filter_map(|task| task.schedule.every).min();
        start(arrange(
            due,
            every.map_or(0.0, |every| every.as_millis() as f64),
        ));
        Ok(())
    }

    fn report(&self, name: &str, error: &str) {
        warn(&format!(
            "Incular: the background task {name:?} failed: {error}"
        ));
    }
}

/// Keeps other pages and the worker from running a task.
struct PageLock(f64);

impl Drop for PageLock {
    fn drop(&mut self) {
        unlock(self.0);
    }
}

/// `navigator.onLine`, which pages and workers have.
pub(crate) fn is_online() -> bool {
    let navigator = js_sys::Reflect::get(&js_sys::global(), &"navigator".into());
    navigator
        .and_then(|navigator| js_sys::Reflect::get(&navigator, &"onLine".into()))
        .is_ok_and(|online| online != JsValue::FALSE)
}

fn answer<T: 'static>(work: impl Future<Output = Result<T, JsValue>> + 'static) -> DeviceFuture<T> {
    let (reply, answer): (DeviceReply<T>, _) = DeviceFuture::channel();
    spawn_local(async move {
        reply.send(work.await.map_err(|error| js_error(&error)));
    });
    answer
}

/// For what helps only a page that closes.
fn start(work: impl Future<Output = Result<(), JsValue>> + 'static) {
    spawn_local(async move {
        if let Err(error) = work.await {
            warn(&format!(
                "Incular: background tasks run only while the page is open: {}",
                js_error(&error)
            ));
        }
    });
}

fn warn(message: &str) {
    web_sys::console::warn_1(&message.into());
}
