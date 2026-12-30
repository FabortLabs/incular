//! Notifications of the page. `notifications.js` shows them through a service
//! worker, which also hears of clicks after the page was closed.

use crate::permissions::js_error;
use incular_platform::{
    CapabilitySupport,
    device::DeviceReply,
    notifications::{
        Capabilities, Notification, NotificationHost, Response, deliver, install_host,
    },
};
use js_sys::Reflect;
use std::future::Future;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::spawn_local;

#[wasm_bindgen(module = "/src/notifications.js")]
extern "C" {
    fn has_actions() -> bool;

    fn can_launch() -> bool;

    fn listen(deliver: &Closure<dyn Fn(String)>);

    #[wasm_bindgen(catch)]
    async fn show(
        id: &str,
        title: &str,
        body: &str,
        silent: bool,
        tap: &str,
        actions: Vec<String>,
    ) -> Result<(), JsValue>;

    #[wasm_bindgen(catch)]
    async fn cancel(id: Option<&str>) -> Result<(), JsValue>;
}

pub(crate) fn install() {
    // iPhones have them only for pages on the home screen.
    let offered = web_sys::window()
        .is_some_and(|window| Reflect::has(&window, &"Notification".into()).unwrap_or(false));
    let support = |supported| {
        if offered && supported {
            CapabilitySupport::Supported
        } else {
            CapabilitySupport::Unsupported
        }
    };
    install_host(
        Capabilities::new(support(true))
            .actions(support(has_actions()))
            .schedule(CapabilitySupport::Unsupported)
            .launch(support(can_launch())),
        WebNotifications,
    );
    let respond = Closure::new(|response: String| {
        if let Some(response) = Response::from_json(&response) {
            deliver(&response);
        }
    });
    listen(&respond);
    // The page listens until it closes.
    respond.forget();
}

/// For the service worker that runs background tasks. Its notifications open
/// the page, which hears of the responses.
pub(crate) fn install_in_worker() {
    let supported = CapabilitySupport::Supported;
    install_host(
        Capabilities::new(supported)
            .actions(CapabilitySupport::from_supported(has_actions()))
            .schedule(CapabilitySupport::Unsupported),
        WebNotifications,
    );
}

struct WebNotifications;

impl NotificationHost for WebNotifications {
    fn show(&self, notification: Notification, reply: DeviceReply<()>) {
        run(reply, async move {
            let actions = notification
                .actions
                .iter()
                .flat_map(|action| {
                    let response = notification.response(Some(action)).to_json();
                    [action.id.clone(), action.label.clone(), response]
                })
                .collect();
            show(
                &notification.id,
                &notification.title,
                &notification.body,
                notification.silent,
                &notification.response(None).to_json(),
                actions,
            )
            .await
        });
    }

    fn cancel(&self, id: Option<String>, reply: DeviceReply<()>) {
        run(reply, async move { cancel(id.as_deref()).await });
    }
}

fn run(reply: DeviceReply<()>, work: impl Future<Output = Result<(), JsValue>> + 'static) {
    spawn_local(async move {
        reply.send(work.await.map_err(|error| js_error(&error)));
    });
}
