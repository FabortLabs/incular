//! Pointer Events' pen branch. Winit 0.30 treats a pen as a mouse and
//! ignores its pointercancel; intercept only confirmed pens at the owned
//! canvas, leaving ordinary mouse and touch delivery untouched.
use incular_core::{
    NormalizedPressure, PointerContactMetadata, PointerDeviceKind, PointerSampleMetadata,
    StylusMetadata, StylusOrientation,
};
use incular_desktop::{NativePenChange, NativePenEvent, NativePenSink};
use incular_platform::{CapabilitySupport, NativePointerSample};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::Rc,
};
use wasm_bindgen::{JsCast as _, JsValue, closure::Closure};
use web_sys::{HtmlCanvasElement, PointerEvent};
use winit::{
    dpi::PhysicalPosition,
    platform::web::WindowExtWebSys as _,
    window::{Window, WindowId},
};

const MAX_CONTACTS: usize = 32;
const MAX_COALESCED: u32 = 256;

#[derive(Default)]
struct Captures {
    active: HashSet<i32>,
    // Do not turn motion from a previously cancelled stroke into a new
    // Down after focus loss. A new pointerdown or release ends this fence.
    blocked: HashSet<i32>,
}

struct Listener {
    event: &'static str,
    callback: Closure<dyn FnMut(PointerEvent)>,
}

struct Registration {
    canvas: HtmlCanvasElement,
    captures: Rc<RefCell<Captures>>,
    listeners: Vec<Listener>,
}

impl Registration {
    fn reset(&self) {
        let active = {
            let mut captures = self.captures.borrow_mut();
            let active = std::mem::take(&mut captures.active);
            captures.blocked.extend(active.iter().copied());
            if captures.blocked.len() > MAX_CONTACTS {
                // Browser pointer IDs are ephemeral and bounded by current
                // pointers. Preserve all current fences on a real reset.
                captures.blocked.retain(|id| active.contains(id));
            }
            active
        };
        for pointer in active {
            if self.canvas.has_pointer_capture(pointer) {
                let _ = self.canvas.release_pointer_capture(pointer);
            }
        }
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        for listener in &self.listeners {
            let _ = self.canvas.remove_event_listener_with_callback_and_bool(
                listener.event,
                listener.callback.as_ref().unchecked_ref(),
                true,
            );
        }
        self.reset();
    }
}

#[derive(Default)]
pub(crate) struct Pens {
    sink: RefCell<Option<NativePenSink>>,
    windows: RefCell<HashMap<WindowId, Registration>>,
}

pub(crate) fn supported() -> bool {
    web_sys::window().is_some_and(|window| {
        js_sys::Reflect::get(window.as_ref(), &JsValue::from_str("PointerEvent"))
            .is_ok_and(|ctor| ctor.is_function())
    })
}

impl Pens {
    pub(crate) fn start(&self, sink: NativePenSink) {
        *self.sink.borrow_mut() = Some(sink);
    }

    pub(crate) fn register(&self, window: &Window) -> CapabilitySupport {
        let Some(canvas) = window.canvas() else {
            return CapabilitySupport::Unsupported;
        };
        let Some(sink) = self.sink.borrow().clone().filter(|_| supported()) else {
            return CapabilitySupport::Unsupported;
        };
        let id = window.id();
        let captures = Rc::new(RefCell::new(Captures::default()));
        let mut registration = Registration {
            canvas: canvas.clone(),
            captures: captures.clone(),
            listeners: Vec::new(),
        };
        for event_type in [
            "pointerover",
            "pointerdown",
            "pointermove",
            "pointerup",
            "pointercancel",
            "pointerout",
            "lostpointercapture",
        ] {
            let canvas = canvas.clone();
            let captures = captures.clone();
            let sink = sink.clone();
            let callback = Closure::<dyn FnMut(PointerEvent)>::new(move |event: PointerEvent| {
                receive(&canvas, &captures, &sink, id, event_type, event);
            });
            if registration
                .canvas
                .add_event_listener_with_callback_and_bool(
                    event_type,
                    callback.as_ref().unchecked_ref(),
                    true,
                )
                .is_err()
            {
                // Drop removes all earlier listeners; no partial capture.
                return CapabilitySupport::Unsupported;
            }
            registration.listeners.push(Listener {
                event: event_type,
                callback,
            });
        }
        self.windows.borrow_mut().insert(id, registration);
        CapabilitySupport::Supported
    }

    pub(crate) fn reset(&self, id: WindowId) {
        if let Some(registration) = self.windows.borrow().get(&id) {
            registration.reset();
        }
    }

    pub(crate) fn unregister(&self, id: WindowId) {
        let registration = self.windows.borrow_mut().remove(&id);
        drop(registration);
    }
}

fn number(event: &PointerEvent, name: &str) -> Option<f64> {
    js_sys::Reflect::get(event.as_ref(), &JsValue::from_str(name))
        .ok()?
        .as_f64()
        .filter(|v| v.is_finite())
}

fn metadata(event: &PointerEvent) -> NativePointerSample {
    // W3C Pointer Events: eraser uses button 5 / buttons bit 32, barrel bit 2.
    // The browser may not expose eraser identity while hovering.
    let buttons = event.buttons();
    let eraser = buttons & 32 != 0 || event.button() == 5;
    let in_contact = buttons & (1 | 32) != 0;
    let pressure = number(event, "pressure").and_then(NormalizedPressure::new);
    let tilt = number(event, "tiltX").zip(number(event, "tiltY"));
    let orientation = tilt.and_then(|(x, y)| StylusOrientation::from_tilt_degrees(x, y));
    // Flutter 3.50 web pointer_binding.dart: signed largest axis, radians.
    let scalar_tilt = tilt.filter(|_| orientation.is_some()).map_or(0., |(x, y)| {
        (if x.abs() > y.abs() { x } else { y }).to_radians() as f32
    });
    NativePointerSample {
        device: None,
        kind: if eraser {
            PointerDeviceKind::InvertedStylus
        } else {
            PointerDeviceKind::Stylus
        },
        sample: PointerSampleMetadata {
            pressure,
            stylus: Some(StylusMetadata {
                orientation,
                barrel_button: buttons & 2 != 0,
            }),
            contact: PointerContactMetadata {
                raw_pressure: pressure.map(NormalizedPressure::get),
                pressure_min: 0.,
                pressure_max: 1.,
                tilt: scalar_tilt,
                ..PointerContactMetadata::DEFAULT
            },
        },
        in_contact: Some(in_contact),
    }
}

fn position(
    event: &PointerEvent,
    original: &PointerEvent,
    canvas: &HtmlCanvasElement,
) -> PhysicalPosition<f64> {
    // Native offsetX/Y are double precision and follow Winit's own canvas
    // coordinate convention (relative to padding edge). Coalesced events
    // may have no target; translate their client delta from the original
    // positioned event, taking a CSS-scaled canvas into account.
    let offset = number(original, "offsetX").zip(number(original, "offsetY"));
    let local = if event == original || event.target().is_some() {
        number(event, "offsetX").zip(number(event, "offsetY"))
    } else {
        offset.and_then(|(x, y)| {
            let rect = canvas.get_bounding_client_rect();
            let sx = f64::from(canvas.offset_width()) / rect.width();
            let sy = f64::from(canvas.offset_height()) / rect.height();
            Some((
                x + (number(event, "clientX")? - number(original, "clientX")?) * sx,
                y + (number(event, "clientY")? - number(original, "clientY")?) * sy,
            ))
        })
    };
    let (x, y) = local.unwrap_or((f64::NAN, f64::NAN));
    let scale = web_sys::window().map_or(f64::NAN, |window| window.device_pixel_ratio());
    PhysicalPosition::new(x * scale, y * scale)
}

fn receive(
    canvas: &HtmlCanvasElement,
    captures: &RefCell<Captures>,
    sink: &NativePenSink,
    window: WindowId,
    event_type: &str,
    event: PointerEvent,
) {
    if event.pointer_type() != "pen" {
        return;
    }
    // Confirmed pen event; Winit would emit a mouse alias or omit it.
    // Prevent compatibility mouse generation as well. Native page targets
    // other than this canvas and other pointer kinds remain untouched.
    event.stop_immediate_propagation();
    if event.cancelable() {
        event.prevent_default();
    }
    let id = event.pointer_id();
    let sample = metadata(&event);
    let in_contact = sample.in_contact == Some(true);
    let mut acquire = false;
    let mut release = false;
    let change = {
        let mut state = captures.borrow_mut();
        if event_type == "pointerdown"
            || (!in_contact && matches!(event_type, "pointermove" | "pointerup" | "pointerover"))
        {
            state.blocked.remove(&id);
        } else if state.blocked.contains(&id)
            && !matches!(
                event_type,
                "pointercancel" | "pointerout" | "lostpointercapture"
            )
        {
            return;
        }
        match event_type {
            "pointercancel" => {
                state.active.remove(&id);
                state.blocked.remove(&id);
                release = true;
                NativePenChange::Cancel
            }
            "pointerout" if canvas.has_pointer_capture(id) => return,
            "pointerout" => {
                state.active.remove(&id);
                state.blocked.remove(&id);
                NativePenChange::Leave
            }
            "lostpointercapture" => {
                state.active.remove(&id);
                NativePenChange::LostCapture
            }
            _ => {
                if in_contact && !state.active.contains(&id) {
                    // Entering the canvas with a tip already held is
                    // not a press, even if the event reports button 0.
                    // A chorded tip/eraser transition may arrive as move.
                    if event_type != "pointerdown"
                        && !(event_type == "pointermove" && matches!(event.button(), 0 | 5))
                    {
                        return;
                    }
                    if state.active.len() >= MAX_CONTACTS {
                        return;
                    }
                    state.active.insert(id);
                    acquire = true;
                } else if !in_contact && state.active.remove(&id) {
                    release = true;
                }
                if acquire {
                    NativePenChange::Begin
                } else {
                    NativePenChange::Sample
                }
            }
        }
    };
    if event_type == "pointerdown" || acquire {
        let _ = canvas.focus();
    }
    if acquire {
        let _ = canvas.set_pointer_capture(id); // Synthetic events and older browsers may refuse.
    }
    let emit = |item: &PointerEvent| {
        let sample = metadata(item);
        sink(
            window,
            NativePenEvent {
                token: id as u32 as u64,
                position: position(item, &event, canvas),
                sample,
                change,
            },
        );
    };
    if event_type == "pointermove" {
        // Match the browser/Flutter coalesced sequence rather than emitting
        // both the containing event and its samples.
        let coalesced =
            js_sys::Reflect::get(event.as_ref(), &JsValue::from_str("getCoalescedEvents"))
                .ok()
                .and_then(|f| f.dyn_into::<js_sys::Function>().ok())
                .and_then(|f| f.call0(event.as_ref()).ok())
                .and_then(|a| a.dyn_into::<js_sys::Array>().ok());
        let mut emitted = false;
        if let Some(samples) = coalesced {
            let count = samples.length();
            // A hostile page cannot enqueue an unbounded array of samples.
            // Keep the latest positions if an implementation returns more.
            for index in count.saturating_sub(MAX_COALESCED)..count {
                if let Ok(item) = samples.get(index).dyn_into::<PointerEvent>()
                    && item.pointer_id() == id
                    && item.pointer_type() == "pen"
                {
                    emit(&item);
                    emitted = true;
                }
            }
        }
        if !emitted {
            emit(&event);
        }
    } else {
        emit(&event);
    }
    if release && canvas.has_pointer_capture(id) {
        let _ = canvas.release_pointer_capture(id);
    }
}
