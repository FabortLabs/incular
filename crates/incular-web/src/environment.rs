//! Page-level system preferences and lifecycle. Browser CSS pixels already
//! exclude device pixel ratio and page zoom; expose only the root font-size
//! multiplier, not a second application of either scaling factor.
use incular_platform::{
    AppLifecycleState, PlatformLifecycle, SystemEnvironmentPreferences, canonicalize_system_locales,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
};
use wasm_bindgen::{JsCast as _, JsValue, closure::Closure};

const REDUCED_MOTION: &str = "(prefers-reduced-motion: reduce)";
const HIGH_CONTRAST: &str = "(prefers-contrast: more), (forced-colors: active)";
/// Intl has no clock-format change event; this low-rate check is only
/// enabled for visible pages, and never wakes the runtime on equal values.
const CLOCK_CHECK_MS: i32 = 30_000;

#[derive(Default)]
struct WatchState {
    changed: bool,
    preferences: Option<SystemEnvironmentPreferences>,
    lifecycle: Vec<PlatformLifecycle>,
    app_lifecycle: Option<AppLifecycleState>,
}

impl WatchState {
    fn refresh_preferences(&mut self) -> bool {
        let preferences = read_preferences();
        if self.preferences.as_ref() == Some(&preferences) {
            return false;
        }
        self.preferences = Some(preferences);
        self.changed = true;
        true
    }

    fn refresh_clock(&mut self) -> bool {
        let clock = hour_cycle();
        let Some(preferences) = self.preferences.as_mut() else {
            return self.refresh_preferences();
        };
        if preferences.always_use_24_hour_format == clock {
            return false;
        }
        preferences.always_use_24_hour_format = clock;
        self.changed = true;
        true
    }

    fn page_visibility(&mut self, visibility: web_sys::VisibilityState) {
        let (lifecycle, app_lifecycle) = if visibility == web_sys::VisibilityState::Visible {
            (PlatformLifecycle::Resumed, AppLifecycleState::Resumed)
        } else {
            (PlatformLifecycle::Suspended, AppLifecycleState::Hidden)
        };
        self.lifecycle.push(lifecycle);
        self.app_lifecycle = Some(app_lifecycle);
    }
}

#[derive(Default)]
pub(crate) struct WebEnvironment {
    state: Rc<RefCell<WatchState>>,
    watch: RefCell<Option<WatchLease>>,
}

#[derive(Default)]
struct WatchLease {
    listeners: Vec<Listener>,
    // This lease disconnects the resize observer and removes its sentinel.
    font_size: Option<FontSizeWatch>,
    clock: Option<Rc<ClockWatch>>,
}

impl WebEnvironment {
    pub(crate) fn preferences(&self) -> SystemEnvironmentPreferences {
        self.state
            .borrow()
            .preferences
            .clone()
            .unwrap_or_else(read_preferences)
    }

    pub(crate) fn app_lifecycle_state(&self) -> Option<AppLifecycleState> {
        self.state.borrow().app_lifecycle
    }

    /// The owned watcher is installed once and detached on application drop.
    /// Browser events and a 1rem sentinel's resize observer notify us of the
    /// changes the page can observe. Intl alone has no change event, so
    /// its clock preference is rechecked at low rate only while visible.
    pub(crate) fn start_watch(&self, wake: Arc<dyn Fn() + Send + Sync>) {
        let mut installed = self.watch.borrow_mut();
        if installed.is_some() {
            return;
        }
        let Some(window) = web_sys::window() else {
            return;
        };
        self.state.borrow_mut().preferences = Some(read_preferences());
        let mut lease = WatchLease::default();
        let mut add =
            |target: &web_sys::EventTarget, event, record: Box<dyn Fn(&mut WatchState) -> bool>| {
                if let Some(listener) = listen(target, event, &self.state, &wake, record) {
                    lease.listeners.push(listener);
                }
            };
        for query in [REDUCED_MOTION, HIGH_CONTRAST] {
            if let Ok(Some(list)) = window.match_media(query) {
                add(&list, "change", Box::new(WatchState::refresh_preferences));
            }
        }
        for event in ["languagechange", "resize"] {
            add(&window, event, Box::new(WatchState::refresh_preferences));
        }
        // Flutter's page lifecycle rule is unchanged. Focus and visibility
        // also refresh the clock format; no browser exposes a separate
        // regional hour-cycle change event.
        self.state.borrow_mut().app_lifecycle = Some(AppLifecycleState::Resumed);
        for (event, app_lifecycle) in [
            ("focus", AppLifecycleState::Resumed),
            ("blur", AppLifecycleState::Inactive),
        ] {
            add(
                &window,
                event,
                Box::new(move |state| {
                    state.app_lifecycle = Some(app_lifecycle);
                    state.refresh_preferences();
                    true
                }),
            );
        }
        if let Some(document) = window.document() {
            let observed = document.clone();
            let clock = Rc::new(ClockWatch::new(&window, &self.state, &wake));
            clock.set_visible(document.visibility_state() == web_sys::VisibilityState::Visible);
            let clock_for_event = clock.clone();
            add(
                &document,
                "visibilitychange",
                Box::new(move |state| {
                    let visibility = observed.visibility_state();
                    clock_for_event.set_visible(visibility == web_sys::VisibilityState::Visible);
                    state.page_visibility(visibility);
                    state.refresh_preferences();
                    true
                }),
            );
            lease.font_size = FontSizeWatch::new(&document, &self.state, &wake);
            lease.clock = Some(clock);
        }
        *installed = Some(lease);
    }

    pub(crate) fn take_change(&self) -> bool {
        std::mem::take(&mut self.state.borrow_mut().changed)
    }

    pub(crate) fn take_lifecycle_events(&self) -> Vec<PlatformLifecycle> {
        std::mem::take(&mut self.state.borrow_mut().lifecycle)
    }
}

fn read_preferences() -> SystemEnvironmentPreferences {
    let window = web_sys::window();
    let locales = window.as_ref().map(|window| {
        canonicalize_system_locales(
            window
                .navigator()
                .languages()
                .iter()
                .filter_map(|language| language.as_string()),
        )
    });
    SystemEnvironmentPreferences {
        locales: locales.filter(|locales| !locales.is_empty()),
        reduced_motion: media_matches(REDUCED_MOTION),
        high_contrast: media_matches(HIGH_CONTRAST),
        always_use_24_hour_format: hour_cycle(),
        text_scale: window.and_then(|window| root_text_scale(&window)),
        ..SystemEnvironmentPreferences::default()
    }
}

fn media_matches(query: &str) -> Option<bool> {
    Some(web_sys::window()?.match_media(query).ok()??.matches())
}

fn root_text_scale(window: &web_sys::Window) -> Option<f32> {
    let root = window.document()?.document_element()?;
    let computed = window.get_computed_style(&root).ok()??;
    let size = computed.get_property_value("font-size").ok()?;
    let css_pixels = size.trim().strip_suffix("px")?.parse::<f32>().ok()?;
    let scale = css_pixels / 16.;
    (scale.is_finite() && scale > 0.).then_some(scale)
}

fn hour_cycle() -> Option<bool> {
    // A bare DateTimeFormat resolves dates only and omits hourCycle. Request
    // an hour but do not override the default locale or hour12 option.
    // Use fallible JS calls so a host without Intl reports None.
    use js_sys::{Array, Function, Object, Reflect};
    let intl = Reflect::get(&js_sys::global(), &JsValue::from_str("Intl")).ok()?;
    let constructor = Reflect::get(&intl, &JsValue::from_str("DateTimeFormat"))
        .ok()?
        .dyn_into::<Function>()
        .ok()?;
    let options = Object::new();
    if !Reflect::set(
        &options,
        &JsValue::from_str("hour"),
        &JsValue::from_str("numeric"),
    )
    .ok()?
    {
        return None;
    }
    let args = Array::new();
    args.push(&JsValue::UNDEFINED);
    args.push(&options);
    let formatter = Reflect::construct(&constructor, &args).ok()?;
    let resolved = Reflect::get(&formatter, &JsValue::from_str("resolvedOptions"))
        .ok()?
        .dyn_into::<Function>()
        .ok()?
        .call0(&formatter)
        .ok()?;
    match Reflect::get(&resolved, &JsValue::from_str("hourCycle"))
        .ok()?
        .as_string()?
        .as_str()
    {
        "h23" | "h24" => Some(true),
        "h11" | "h12" => Some(false),
        _ => None,
    }
}

struct Listener {
    target: web_sys::EventTarget,
    event: &'static str,
    callback: Closure<dyn FnMut()>,
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = self.target.remove_event_listener_with_callback(
            self.event,
            self.callback.as_ref().unchecked_ref(),
        );
    }
}

fn listen(
    target: &web_sys::EventTarget,
    event: &'static str,
    state: &Rc<RefCell<WatchState>>,
    wake: &Arc<dyn Fn() + Send + Sync>,
    record: impl Fn(&mut WatchState) -> bool + 'static,
) -> Option<Listener> {
    let state = Rc::downgrade(state);
    let wake = wake.clone();
    let callback = Closure::<dyn FnMut()>::new(move || {
        if let Some(state) = state.upgrade()
            && let Ok(mut state) = state.try_borrow_mut()
            && record(&mut state)
        {
            drop(state);
            wake();
        }
    });
    target
        .add_event_listener_with_callback(event, callback.as_ref().unchecked_ref())
        .ok()?;
    Some(Listener {
        target: target.clone(),
        event,
        callback,
    })
}

struct ClockWatch {
    window: web_sys::Window,
    interval: Cell<Option<i32>>,
    callback: Closure<dyn FnMut()>,
}

impl ClockWatch {
    fn new(
        window: &web_sys::Window,
        state: &Rc<RefCell<WatchState>>,
        wake: &Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        let state = Rc::downgrade(state);
        let wake = wake.clone();
        let callback = Closure::<dyn FnMut()>::new(move || {
            if let Some(state) = state.upgrade()
                && let Ok(mut state) = state.try_borrow_mut()
                && state.refresh_clock()
            {
                drop(state);
                wake();
            }
        });
        Self {
            window: window.clone(),
            interval: Cell::new(None),
            callback,
        }
    }

    fn set_visible(&self, visible: bool) {
        if visible {
            if self.interval.get().is_none() {
                self.interval.set(
                    self.window
                        .set_interval_with_callback_and_timeout_and_arguments_0(
                            self.callback.as_ref().unchecked_ref(),
                            CLOCK_CHECK_MS,
                        )
                        .ok(),
                );
            }
        } else if let Some(interval) = self.interval.take() {
            self.window.clear_interval_with_handle(interval);
        }
    }
}

impl Drop for ClockWatch {
    fn drop(&mut self) {
        self.set_visible(false);
    }
}

/// Watching the root element's box is insufficient: font-size can change
/// without changing its viewport dimensions. A hidden, fixed 1rem square
/// tracks that computed value without entering document flow or semantics.
struct FontSizeWatch {
    observer: web_sys::ResizeObserver,
    element: web_sys::Element,
    _callback: Closure<dyn FnMut(js_sys::Array, web_sys::ResizeObserver)>,
}

impl FontSizeWatch {
    fn new(
        document: &web_sys::Document,
        state: &Rc<RefCell<WatchState>>,
        wake: &Arc<dyn Fn() + Send + Sync>,
    ) -> Option<Self> {
        let element = document.create_element("div").ok()?;
        element.set_attribute("aria-hidden", "true").ok()?;
        element.set_attribute("inert", "").ok()?;
        element
            .set_attribute("data-incular-font-scale-watch", "")
            .ok()?;
        element.set_attribute("style",
            "position:fixed!important;display:block!important;left:0!important;top:0!important;width:1rem!important;height:1rem!important;visibility:hidden!important;pointer-events:none!important;contain:strict!important;box-sizing:content-box!important;min-width:0!important;max-width:none!important;min-height:0!important;max-height:none!important;padding:0!important;border:0!important;margin:0!important;overflow:hidden!important"
        ).ok()?;
        let state = Rc::downgrade(state);
        let wake = wake.clone();
        let callback =
            Closure::<dyn FnMut(js_sys::Array, web_sys::ResizeObserver)>::new(move |_, _| {
                if let Some(state) = state.upgrade()
                    && let Ok(mut state) = state.try_borrow_mut()
                    && state.refresh_preferences()
                {
                    drop(state);
                    wake();
                }
            });
        let observer = web_sys::ResizeObserver::new(callback.as_ref().unchecked_ref()).ok()?;
        let parent = document
            .body()
            .map(web_sys::Element::from)
            .or_else(|| document.document_element())?;
        parent.append_child(&element).ok()?;
        observer.observe(&element);
        Some(Self {
            observer,
            element,
            _callback: callback,
        })
    }
}

impl Drop for FontSizeWatch {
    fn drop(&mut self) {
        self.observer.disconnect();
        self.element.remove();
    }
}
