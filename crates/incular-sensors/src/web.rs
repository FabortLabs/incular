use crate::{Control, Emitter, North, Request, Sensor, SensorError, Value, Vector3, normalize};
use js_sys::{Function, Promise, Reflect};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{Document, Event, VisibilityState, Window};

struct Active {
    window: Window,
    names: &'static [&'static str],
    listener: Closure<dyn FnMut(Event)>,
    document: Document,
    visibility: Closure<dyn FnMut(Event)>,
    timeout: i32,
    _deadline: Closure<dyn FnMut()>,
}
impl Drop for Active {
    fn drop(&mut self) {
        for name in self.names {
            let _ = self
                .window
                .remove_event_listener_with_callback(name, self.listener.as_ref().unchecked_ref());
        }
        let _ = self.document.remove_event_listener_with_callback(
            "visibilitychange",
            self.visibility.as_ref().unchecked_ref(),
        );
        self.window.clear_timeout_with_handle(self.timeout);
    }
}
thread_local! { static ACTIVE: RefCell<HashMap<u64, Active>> = RefCell::default(); }

pub(crate) fn answer(request: Request) {
    match request {
        Request::Authorize(control) => authorize(control),
        Request::Start(emitter) => start(emitter),
        // Avoid destroying a closure while it is executing.
        Request::Stop(id) => spawn_local(async move {
            ACTIVE.with_borrow_mut(|active| {
                active.remove(&id);
            });
        }),
    }
}

fn get(object: &JsValue, name: &str) -> Option<JsValue> {
    Reflect::get(object, &JsValue::from_str(name))
        .ok()
        .filter(|value| !value.is_null() && !value.is_undefined())
}
fn number(object: &JsValue, name: &str) -> Option<f64> {
    get(object, name)?.as_f64().filter(|n| n.is_finite())
}

fn authorize(control: Control) {
    let constructor = match control.sensor() {
        Sensor::Accelerometer | Sensor::Gyroscope => "DeviceMotionEvent",
        Sensor::Compass => "DeviceOrientationEvent",
        _ => return control.fail(SensorError::Unsupported),
    };
    let Some(window) = web_sys::window() else {
        return control.fail(SensorError::Unsupported);
    };
    if get(&window, "isSecureContext").and_then(|v| v.as_bool()) != Some(true) {
        return control.fail(SensorError::Unsupported);
    }
    let Some(class) = get(&window, constructor) else {
        return control.fail(SensorError::Unsupported);
    };
    let Some(request) =
        get(&class, "requestPermission").and_then(|function| function.dyn_into::<Function>().ok())
    else {
        return control.authorize();
    };
    let active = get(&window.navigator(), "userActivation")
        .and_then(|v| get(&v, "isActive"))
        .and_then(|v| v.as_bool());
    if active == Some(false) {
        return control.fail(SensorError::NeedsUserGesture);
    }
    // Safari requires the call itself (not the promise continuation) inside
    // the click. The absolute flag requests compass access where specified.
    let answer = if control.sensor() == Sensor::Compass {
        request.call1(&class, &JsValue::TRUE)
    } else {
        request.call0(&class)
    };
    let Ok(answer) = answer else {
        return control.fail(SensorError::NeedsUserGesture);
    };
    spawn_local(async move {
        let Ok(answer) = JsFuture::from(Promise::resolve(&answer)).await else {
            return control.fail(SensorError::PermissionDenied);
        };
        if answer.as_string().as_deref() == Some("granted") {
            control.authorize();
        } else {
            control.fail(SensorError::PermissionDenied);
        }
    });
}

fn start(emitter: Emitter) {
    if !emitter.is_current() {
        return;
    }
    let Some(window) = web_sys::window() else {
        return emitter.fail(SensorError::Unsupported);
    };
    let Some(document) = window.document() else {
        return emitter.fail(SensorError::Unsupported);
    };
    if document.visibility_state() == VisibilityState::Hidden {
        // A browser may suspend frames before the application lifecycle callback.
        incular_platform::device::visibility::set_app_visible(false);
        return;
    }
    let names: &[&str] = if emitter.sensor() == Sensor::Compass {
        &["deviceorientationabsolute", "deviceorientation"]
    } else {
        &["devicemotion"]
    };
    let received = Rc::new(Cell::new(false));
    let event_received = received.clone();
    let event_emitter = emitter.clone();
    let observed = document.clone();
    let closure = Closure::wrap(Box::new(move |event: Event| {
        if observed.visibility_state() == VisibilityState::Hidden {
            incular_platform::device::visibility::set_app_visible(false);
            return;
        }
        if let Some(value) = sample(event.as_ref(), event_emitter.sensor()) {
            event_received.set(true);
            event_emitter.send(value);
        }
    }) as Box<dyn FnMut(Event)>);
    for name in names {
        if window
            .add_event_listener_with_callback(name, closure.as_ref().unchecked_ref())
            .is_err()
        {
            for earlier in names {
                let _ = window
                    .remove_event_listener_with_callback(earlier, closure.as_ref().unchecked_ref());
            }
            return emitter.fail(SensorError::Unavailable);
        }
    }
    let observed = document.clone();
    let visibility = Closure::wrap(Box::new(move |_: Event| {
        if observed.visibility_state() == VisibilityState::Hidden {
            // Do not wait for a requestAnimationFrame that might never arrive.
            // The application resumes the stream when its lifecycle returns.
            incular_platform::device::visibility::set_app_visible(false);
        }
    }) as Box<dyn FnMut(Event)>);
    if document
        .add_event_listener_with_callback("visibilitychange", visibility.as_ref().unchecked_ref())
        .is_err()
    {
        for name in names {
            let _ =
                window.remove_event_listener_with_callback(name, closure.as_ref().unchecked_ref());
        }
        return emitter.fail(SensorError::Unavailable);
    }
    let timeout_emitter = emitter.clone();
    let deadline = Closure::wrap(Box::new(move || {
        if !received.get() {
            timeout_emitter.fail(SensorError::Unsupported);
        }
    }) as Box<dyn FnMut()>);
    let timeout = match window.set_timeout_with_callback_and_timeout_and_arguments_0(
        deadline.as_ref().unchecked_ref(),
        5000,
    ) {
        Ok(id) => id,
        Err(_) => {
            for name in names {
                let _ = window
                    .remove_event_listener_with_callback(name, closure.as_ref().unchecked_ref());
            }
            let _ = document.remove_event_listener_with_callback(
                "visibilitychange",
                visibility.as_ref().unchecked_ref(),
            );
            return emitter.fail(SensorError::Unavailable);
        }
    };
    ACTIVE.with_borrow_mut(|active| {
        active.insert(
            emitter.id(),
            Active {
                window,
                names,
                listener: closure,
                document,
                visibility,
                timeout,
                _deadline: deadline,
            },
        );
    });
}

fn sample(event: &JsValue, kind: Sensor) -> Option<Value> {
    let vector = |object: &JsValue, x: &str, y: &str, z: &str| {
        Some(Vector3::new(
            number(object, x)?,
            number(object, y)?,
            number(object, z)?,
        ))
    };
    match kind {
        Sensor::Accelerometer => Some(Value::Acceleration(vector(
            &get(event, "accelerationIncludingGravity")?,
            "x",
            "y",
            "z",
        )?)),
        Sensor::Gyroscope => Some(Value::Rotation(normalize::rotation_from_degrees(vector(
            &get(event, "rotationRate")?,
            "beta",
            "gamma",
            "alpha",
        )?))),
        Sensor::Compass => {
            if let Some(degrees) = number(event, "webkitCompassHeading")
                && (0.0..360.0).contains(&degrees)
            {
                if number(event, "webkitCompassAccuracy").is_some_and(|accuracy| accuracy < 0.0) {
                    return None;
                }
                return Some(Value::Heading {
                    degrees,
                    north: North::Magnetic,
                });
            }
            if get(event, "absolute")?.as_bool() != Some(true) {
                return None;
            }
            let degrees = normalize::absolute_heading(
                number(event, "alpha")?,
                number(event, "beta")?,
                number(event, "gamma")?,
            )?;
            Some(Value::Heading {
                degrees,
                north: North::AbsoluteUnspecified,
            })
        }
        _ => None,
    }
}
