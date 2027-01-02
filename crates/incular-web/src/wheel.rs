//! Capture owned-canvas wheel events while their DOM metadata is still
//! available. Winit otherwise drops page-mode wheels, discards wheelDelta
//! and delivers synthetic browser pinch Ctrl as an ordinary scroll.
//!
//! The capture listener replaces Winit's one wheel dispatch only, not
//! pointer/key input. As with Winit, the canvas' current prevent-default
//! policy determines whether the page can perform its default action.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    sync::Arc,
};

use incular_core::{Modifiers, Offset, PointerScrollEvent};
use wasm_bindgen::{JsCast as _, JsValue, closure::Closure};
use winit::{
    platform::web::WindowExtWebSys as _,
    window::{Window, WindowId},
};

use crate::wheel_sample::{PhysicalControl, WheelHistory, WheelSample, WheelView};

thread_local! {
    static INSTALLED: Cell<bool> = const { Cell::new(false) };
    static CONTROL_READY: Cell<bool> = const { Cell::new(false) };
    static CONTROL: RefCell<PhysicalControl> = RefCell::new(PhysicalControl::default());
    static GATES: RefCell<HashMap<WindowId, WheelGate>> = RefCell::new(HashMap::new());
    static EVENTS: RefCell<Vec<(WindowId, PointerScrollEvent)>> = const { RefCell::new(Vec::new()) };
    static LINE_HEIGHT: Cell<Option<f64>> = const { Cell::new(None) };
}

struct WheelGate {
    canvas: web_sys::HtmlCanvasElement,
    listener: Closure<dyn FnMut(web_sys::WheelEvent)>,
}

impl Drop for WheelGate {
    fn drop(&mut self) {
        let _ = self.canvas.remove_event_listener_with_callback_and_bool(
            "wheel",
            self.listener.as_ref().unchecked_ref(),
            true,
        );
    }
}

/// Listen to actual key transitions, including those aimed at the hidden
/// editor or another element. Losing page focus discards stale pressed keys.
pub(super) fn install() {
    let Some(window) = web_sys::window() else {
        return;
    };
    if INSTALLED.replace(true) {
        return;
    }
    let mut control_ready = true;
    for (name, down) in [("keydown", true), ("keyup", false)] {
        let listener = Closure::<dyn FnMut(web_sys::KeyboardEvent)>::new(
            move |event: web_sys::KeyboardEvent| {
                CONTROL.with_borrow_mut(|ctrl| ctrl.key(&event.code(), down));
            },
        );
        if window
            .add_event_listener_with_callback_and_bool(
                name,
                listener.as_ref().unchecked_ref(),
                true,
            )
            .is_ok()
        {
            listener.forget();
        } else {
            control_ready = false;
        }
    }
    // A capture listener would also see non-bubbling blur from a canvas
    // or hidden editor moving focus within the page. Only page/window
    // focus loss invalidates the physical keyboard state.
    let blur = Closure::<dyn FnMut(web_sys::Event)>::new(|_| {
        CONTROL.replace(PhysicalControl::default());
    });
    if window
        .add_event_listener_with_callback_and_bool("blur", blur.as_ref().unchecked_ref(), false)
        .is_ok()
    {
        blur.forget();
    } else {
        control_ready = false;
    }
    CONTROL_READY.set(control_ready);
    if let Some(document) = window.document() {
        let hidden = Closure::<dyn FnMut(web_sys::Event)>::new(|_| {
            if web_sys::window()
                .and_then(|window| window.document())
                .is_some_and(|document| {
                    document.visibility_state() == web_sys::VisibilityState::Hidden
                })
            {
                CONTROL.replace(PhysicalControl::default());
            }
        });
        if document
            .add_event_listener_with_callback("visibilitychange", hidden.as_ref().unchecked_ref())
            .is_ok()
        {
            hidden.forget();
        }
    }
}

fn number(event: &web_sys::WheelEvent, name: &str) -> Option<f64> {
    js_sys::Reflect::get(event.as_ref(), &JsValue::from_str(name))
        .ok()?
        .as_f64()
        .filter(|value| value.is_finite())
}

fn line_height() -> f64 {
    if let Some(height) = LINE_HEIGHT.get() {
        return height;
    }
    let measured = || {
        let window = web_sys::window()?;
        let document = window.document()?;
        let probe = document
            .create_element("div")
            .ok()?
            .dyn_into::<web_sys::HtmlElement>()
            .ok()?;
        let style = probe.style();
        style.set_property("font-size", "initial").ok()?;
        style.set_property("display", "none").ok()?;
        document.body()?.append_child(&probe).ok()?;
        let font_size = window
            .get_computed_style(&probe)
            .ok()
            .flatten()
            .and_then(|style| style.get_property_value("font-size").ok());
        probe.remove();
        font_size?
            .trim()
            .strip_suffix("px")?
            .parse::<f64>()
            .ok()
            .filter(|size| size.is_finite() && *size > 0.)
            .map(|size| size / 4.)
    };
    let height = measured().unwrap_or(16.);
    LINE_HEIGHT.set(Some(height));
    height
}

pub(super) fn install_window(window: &Arc<Window>) {
    let Some(canvas) = window.canvas() else {
        return;
    };
    let Some(browser) = web_sys::window() else {
        return;
    };
    let navigator = browser.navigator();
    let firefox = navigator
        .user_agent()
        .is_ok_and(|ua| ua.contains("Firefox"));
    let macos = navigator
        .platform()
        .is_ok_and(|platform| platform.starts_with("Mac"))
        && navigator.max_touch_points() <= 2;
    let id = window.id();
    let window = Arc::downgrade(window);
    let target = canvas.clone();
    let mut history = WheelHistory::default();
    let listener =
        Closure::<dyn FnMut(web_sys::WheelEvent)>::new(move |event: web_sys::WheelEvent| {
            let Some(window) = window.upgrade() else {
                return;
            };
            // Never steal a wheel from another DOM view/element.
            if !event.target().is_some_and(|element| {
                element.dyn_ref::<web_sys::HtmlCanvasElement>() == Some(&target)
            }) {
                return;
            }
            // The DOM deltas/offsets are doubles even though some web-sys
            // MouseEvent accessors expose integers. Read offsets without
            // rounding just as Winit's web backend does.
            let mode = event.delta_mode();
            let mut modifiers = Modifiers::empty();
            modifiers.set(Modifiers::SHIFT, event.shift_key());
            modifiers.set(Modifiers::CONTROL, event.ctrl_key());
            modifiers.set(Modifiers::ALT, event.alt_key());
            modifiers.set(Modifiers::META, event.meta_key());
            let sample = WheelSample {
                x: event.delta_x(),
                y: event.delta_y(),
                wheel_x: number(&event, "wheelDeltaX"),
                wheel_y: number(&event, "wheelDeltaY"),
                timestamp_ms: Some(event.time_stamp()).filter(|value| value.is_finite()),
                mode,
                position: Offset::new(
                    number(&event, "offsetX").unwrap_or_else(|| f64::from(event.offset_x())) as f32,
                    number(&event, "offsetY").unwrap_or_else(|| f64::from(event.offset_y())) as f32,
                ),
                modifiers,
            };
            let view = WheelView {
                firefox,
                macos,
                physical_width: f64::from(target.width()),
                physical_height: f64::from(target.height()),
                device_pixel_ratio: window.scale_factor(),
                line_height: if mode == 1 { line_height() } else { 0. },
            };
            // Capture on this canvas before Winit's bubble-phase listener.
            // Its wheel event would lose metadata and replay the motion.
            event.stop_immediate_propagation();
            if window.prevent_default() {
                event.prevent_default();
            }
            // If the key listeners could not be installed, preserve the
            // ordinary Control wheel instead of guessing that it is a pinch.
            let physical_ctrl =
                !CONTROL_READY.get() || CONTROL.with_borrow(PhysicalControl::pressed);
            if let Some(scroll) = history.normalize(sample, view, physical_ctrl) {
                let wake = EVENTS.with_borrow_mut(|events| {
                    let first = events.is_empty();
                    events.push((id, scroll));
                    first
                });
                if wake {
                    crate::wake_host();
                }
            }
        });
    let options = web_sys::AddEventListenerOptions::new();
    options.set_capture(true);
    options.set_passive(false);
    if canvas
        .add_event_listener_with_callback_and_add_event_listener_options(
            "wheel",
            listener.as_ref().unchecked_ref(),
            &options,
        )
        .is_ok()
    {
        let old = GATES.with_borrow_mut(|gates| gates.insert(id, WheelGate { canvas, listener }));
        drop(old);
    }
}

pub(super) fn remove_window(id: WindowId) {
    let gate = GATES.with_borrow_mut(|gates| gates.remove(&id));
    drop(gate);
    EVENTS.with_borrow_mut(|events| events.retain(|(window, _)| *window != id));
}

pub(super) fn take_events() -> Vec<(WindowId, PointerScrollEvent)> {
    EVENTS.take()
}
