use crate::{
    Capabilities, DeviceError, NavigationPolicy, policy,
    session::{self, Command, Reply, Shared},
};
use incular_web::{HtmlElementView, register_view_factory};
use incular_widgets::Widget;
use serde_json::{Value, json};
use std::{cell::RefCell, collections::HashMap, sync::Arc};
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use web_sys::{
    HtmlElement, HtmlIFrameElement, MessageEvent, MutationObserver, MutationObserverInit,
};

const VIEW: &str = "incular-webview";
thread_local! {
    static VIEWS: RefCell<HashMap<u64, Mounted>> = RefCell::new(HashMap::new());
    static REGISTERED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
struct Mounted {
    token: u64,
    generation: u64,
    frame: HtmlIFrameElement,
    load: Closure<dyn FnMut(web_sys::Event)>,
    message: Closure<dyn FnMut(MessageEvent)>,
    observer: MutationObserver,
    _mutation: Closure<dyn FnMut(js_sys::Array, MutationObserver)>,
}
impl Drop for Mounted {
    fn drop(&mut self) {
        self.observer.disconnect();
        let _ = self
            .frame
            .remove_event_listener_with_callback("load", self.load.as_ref().unchecked_ref());
        if let Some(window) = web_sys::window() {
            let _ = window.remove_event_listener_with_callback(
                "message",
                self.message.as_ref().unchecked_ref(),
            );
        }
        self.frame.remove();
        if let Some(shared) = session::lookup(self.token) {
            shared.close(self.generation);
        }
    }
}

pub(crate) fn widget(shared: &Arc<Shared>) -> Result<Widget, DeviceError> {
    // Cross-origin iframe navigation is not interceptable. Refuse restrictive
    // policies rather than claiming to enforce them after initial assignment.
    if matches!(shared.options.navigation, NavigationPolicy::Origins(_)) {
        return Err(DeviceError::Unsupported);
    }
    if !REGISTERED.with(|registered| {
        if registered.get() {
            true
        } else {
            let result = register_view_factory(VIEW, |_, params| {
                mount(
                    params
                        .and_then(Value::as_u64)
                        .ok_or("missing web view token")?,
                )
            });
            registered.set(result);
            result
        }
    }) {
        return Err(DeviceError::Unavailable);
    }
    Ok(HtmlElementView::new(VIEW)
        .creation_params(json!(shared.token))
        .into())
}

fn mount(token: u64) -> Result<HtmlElement, JsValue> {
    let shared = session::lookup(token).ok_or("web view disposed")?;
    let window = web_sys::window().ok_or("no browser window")?;
    let document = window.document().ok_or("no document")?;
    let frame: HtmlIFrameElement = document.create_element("iframe")?.dyn_into()?;
    frame.set_attribute("title", "Web content")?;
    frame.set_attribute("style", "width:100%;height:100%;border:0;display:block")?;
    frame.set_attribute("referrerpolicy", "no-referrer")?;
    let sandbox = match (
        shared.options.javascript,
        shared.options.trusted_same_origin,
    ) {
        (true, true) => "allow-scripts allow-same-origin",
        (true, false) => "allow-scripts",
        (false, true) => "allow-same-origin",
        (false, false) => "",
    };
    frame.set_attribute("sandbox", sandbox)?;
    let occupied = VIEWS.with_borrow(|views| views.contains_key(&token));
    if occupied {
        return Err("web view already mounted".into());
    }
    let capabilities = Capabilities {
        load: true,
        reload: shared.options.trusted_same_origin,
        javascript: shared.options.javascript && shared.options.trusted_same_origin,
        messages: shared.options.javascript
            && shared.options.trusted_same_origin
            && !shared.options.message_origins.is_empty(),
        ..Default::default()
    };
    let generation = shared.begin(capabilities).ok_or("web view unavailable")?;
    let result = (|| {
        let loaded_frame = frame.clone();
        let load = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
            if let Some(shared) = session::lookup(token) {
                // iframe load is not evidence of a successful HTTP response.
                // Read the actual final URL only if the same-origin policy permits.
                if loaded_frame.is_connected()
                    && let Ok(location) = frame_url(&loaded_frame)
                {
                    shared.navigation(generation, false, location);
                }
            }
        });
        let message_frame = frame.clone();
        let message = Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
            if !message_frame.is_connected() {
                return;
            }
            let Some(child) = message_frame.content_window() else {
                return;
            };
            // source identity is checked in JS; not an origin supplied by data.
            let Ok(source) = js_sys::Reflect::get(event.as_ref(), &JsValue::from_str("source"))
            else {
                return;
            };
            if !js_sys::Object::is(&source, child.as_ref()) {
                return;
            }
            if let (Some(shared), Some(body)) = (session::lookup(token), event.data().as_string()) {
                shared.message(generation, &event.origin(), true, body);
            }
        });
        let mutation_frame = frame.clone();
        let mut attached = false;
        let mutation = Closure::<dyn FnMut(js_sys::Array, MutationObserver)>::new(move |_, _| {
            if mutation_frame.is_connected() {
                if !attached {
                    attached = true;
                    if let Some(shared) = session::lookup(token) {
                        shared.ready(generation);
                    }
                }
            } else if attached {
                // Defer dropping the observer closure until after this callback.
                let callback = Closure::once_into_js(move || {
                    let removed = VIEWS.with_borrow_mut(|views| {
                        if views
                            .get(&token)
                            .is_some_and(|v| v.generation == generation && !v.frame.is_connected())
                        {
                            views.remove(&token)
                        } else {
                            None
                        }
                    });
                    drop(removed);
                });
                let _ = web_sys::window()
                    .and_then(|w| w.set_timeout_with_callback(callback.unchecked_ref()).ok());
            }
        });
        let observer = MutationObserver::new(mutation.as_ref().unchecked_ref())?;
        let settings = MutationObserverInit::new();
        settings.set_child_list(true);
        settings.set_subtree(true);
        observer.observe_with_options(&document, &settings)?;
        let mounted = Mounted {
            token,
            generation,
            frame: frame.clone(),
            load,
            message,
            observer,
            _mutation: mutation,
        };
        // Any failure after this point drops Mounted, removes both
        // listeners and disconnects the observer.
        mounted
            .frame
            .add_event_listener_with_callback("load", mounted.load.as_ref().unchecked_ref())?;
        window.add_event_listener_with_callback(
            "message",
            mounted.message.as_ref().unchecked_ref(),
        )?;
        Ok::<_, JsValue>(mounted)
    })();
    match result {
        Ok(mounted) => {
            VIEWS.with_borrow_mut(|views| views.insert(token, mounted));
            Ok(frame.unchecked_into())
        }
        Err(error) => {
            shared.close(generation);
            Err(error)
        }
    }
}

fn frame_url(frame: &HtmlIFrameElement) -> Result<String, DeviceError> {
    let child = frame.content_window().ok_or(DeviceError::Unavailable)?;
    let location = child
        .location()
        .href()
        .map_err(|_| DeviceError::Unsupported)?;
    // contentDocument is null for opaque or cross-origin frames, even
    // when they advertise a URL that looks like the app's origin.
    if frame.content_document().is_none() {
        return Err(DeviceError::Unsupported);
    }
    Ok(location)
}
pub(crate) fn execute(shared: &Arc<Shared>, command: Command, reply: Reply) {
    let Some((generation, request)) = shared.request(&command, reply) else {
        return;
    };
    let frame = VIEWS.with_borrow(|views| {
        views
            .get(&shared.token)
            .filter(|view| view.generation == generation)
            .map(|view| view.frame.clone())
    });
    let result = frame.ok_or(DeviceError::Unavailable).and_then(|frame| {
        if !frame.is_connected() {
            return Err(DeviceError::Unavailable);
        }
        match command {
            Command::LoadUrl(url) => {
                frame
                    .remove_attribute("srcdoc")
                    .map_err(|_| DeviceError::Unavailable)?;
                frame.set_src(&url);
                shared.navigation(generation, true, url);
                Ok(Value::Null)
            }
            Command::LoadHtml(html) => {
                frame.set_srcdoc(&html);
                Ok(Value::Null)
            }
            Command::Reload => {
                frame_url(&frame)?;
                frame
                    .content_window()
                    .ok_or(DeviceError::Unavailable)?
                    .location()
                    .reload()
                    .map_err(|_| DeviceError::Unsupported)?;
                Ok(Value::Null)
            }
            Command::Evaluate(source) => {
                frame_url(&frame)?;
                let child = frame.content_window().ok_or(DeviceError::Unavailable)?;
                let eval: js_sys::Function = js_sys::Reflect::get(child.as_ref(), &"eval".into())
                    .map_err(|_| DeviceError::Unsupported)?
                    .dyn_into()
                    .map_err(|_| DeviceError::Unsupported)?;
                let source = format!(
                    "JSON.stringify((0,eval)({}))",
                    serde_json::to_string(&source).map_err(|_| DeviceError::Unavailable)?
                );
                let value = eval
                    .call1(child.as_ref(), &source.into())
                    .map_err(|_| policy::invalid("JavaScript evaluation failed"))?;
                let text = if value.is_undefined() {
                    "null".to_owned()
                } else {
                    value
                        .as_string()
                        .ok_or_else(|| policy::invalid("invalid JavaScript result"))?
                };
                Ok(Value::String(text))
            }
            _ => Err(DeviceError::Unsupported),
        }
    });
    shared.complete(generation, request, result);
}
pub(crate) fn dispose(token: u64) {
    let removed = VIEWS.with_borrow_mut(|views| views.remove(&token));
    drop(removed);
}
