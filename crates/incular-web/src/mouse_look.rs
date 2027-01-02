//! Pointer Lock is asynchronous. Observe the actual document lock owner,
//! never Winit's successful request submission or a global pointer event.
use incular_desktop::{
    NativeMouseLookEnd, NativeMouseLookEvent, NativeMouseLookSink, NativeMouseLookStart,
};
use incular_platform::{PlatformOperationError, PlatformOperationErrorKind};
use js_sys::{Function, Reflect};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use web_sys::{Document, Event, HtmlCanvasElement, PointerEvent};
use winit::{
    platform::web::WindowExtWebSys,
    window::{Window, WindowId},
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Pending,
    Active,
    Cancelled,
    Releasing,
    Finished,
}

fn owns(document: &Document, canvas: &HtmlCanvasElement) -> bool {
    document
        .pointer_lock_element()
        .is_some_and(|element| element == ***canvas)
}

fn rejected() -> PlatformOperationError {
    PlatformOperationError::new(PlatformOperationErrorKind::RejectedByPlatform)
}

pub(crate) fn supported() -> bool {
    web_sys::window()
        .filter(|window| {
            Reflect::get(window.as_ref(), &JsValue::from_str("PointerEvent"))
                .is_ok_and(|v| v.is_function())
        })
        .and_then(|window| window.document())
        .and_then(|document| document.create_element("canvas").ok())
        .and_then(|canvas| {
            Reflect::get(canvas.as_ref(), &JsValue::from_str("requestPointerLock")).ok()
        })
        .is_some_and(|method| method.is_function())
}

fn finish(phase: &Cell<Phase>, resolve: &RefCell<Option<Function>>) {
    phase.set(Phase::Finished);
    if let Some(resolve) = resolve.borrow_mut().take() {
        let _ = resolve.call0(&JsValue::UNDEFINED);
    }
}

struct Registration {
    id: WindowId,
    document: Document,
    canvas: HtmlCanvasElement,
    phase: Rc<Cell<Phase>>,
    resolve: Rc<RefCell<Option<Function>>>,
    settled: js_sys::Promise,
    change: Closure<dyn FnMut(Event)>,
    error: Closure<dyn FnMut(Event)>,
    motion: Closure<dyn FnMut(PointerEvent)>,
    timeout: Closure<dyn FnMut()>,
    timeout_id: Option<i32>,
}

impl Registration {
    fn cancel(&self) {
        match self.phase.get() {
            Phase::Finished => {}
            Phase::Active | Phase::Releasing if !owns(&self.document, &self.canvas) => {
                finish(&self.phase, &self.resolve);
            }
            _ => {
                if owns(&self.document, &self.canvas) {
                    self.phase.set(Phase::Releasing);
                    self.document.exit_pointer_lock();
                } else {
                    self.phase.set(Phase::Cancelled);
                }
            }
        }
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        if self.phase.get() != Phase::Finished {
            self.phase.set(Phase::Cancelled);
            if owns(&self.document, &self.canvas) {
                self.document.exit_pointer_lock();
            }
        }
        let _ = self.document.remove_event_listener_with_callback(
            "pointerlockchange",
            self.change.as_ref().unchecked_ref(),
        );
        let _ = self.document.remove_event_listener_with_callback(
            "pointerlockerror",
            self.error.as_ref().unchecked_ref(),
        );
        let _ = self.canvas.remove_event_listener_with_callback_and_bool(
            "pointermove",
            self.motion.as_ref().unchecked_ref(),
            true,
        );
        if let Some(window) = web_sys::window()
            && let Some(timer) = self.timeout_id
        {
            window.clear_timeout_with_handle(timer);
        }
        // Retain the callback until after clearing the JS timer.
        let _ = &self.timeout;
    }
}

#[derive(Default)]
pub(crate) struct MouseLook(RefCell<Option<Registration>>);

impl Drop for MouseLook {
    fn drop(&mut self) {
        if let Some(registration) = self.0.get_mut().take() {
            registration.cancel();
            if registration.phase.get() != Phase::Finished {
                // The legacy event-only API can grant after this app closes.
                // Retain exactly this cancelled listener until the terminal
                // native event; it only releases our own late grant, never
                // emits input. The promise settles and unregisters on result.
                let settled = registration.settled.clone();
                wasm_bindgen_futures::spawn_local(async move {
                    let _ = wasm_bindgen_futures::JsFuture::from(settled).await;
                    drop(registration);
                });
            }
        }
    }
}

impl MouseLook {
    pub(crate) fn active(&self, window: &Window) -> bool {
        self.0.borrow().as_ref().is_some_and(|registered| {
            registered.id == window.id()
                && registered.phase.get() == Phase::Active
                && owns(&registered.document, &registered.canvas)
        })
    }

    pub(crate) fn begin(
        &self,
        window: &Window,
        sink: NativeMouseLookSink,
    ) -> Result<NativeMouseLookStart, PlatformOperationError> {
        if !supported() {
            return Err(PlatformOperationError::unsupported());
        }
        let browser = web_sys::window().ok_or_else(PlatformOperationError::unavailable)?;
        let document = browser
            .document()
            .ok_or_else(PlatformOperationError::unavailable)?;
        let canvas = window
            .canvas()
            .ok_or_else(PlatformOperationError::unavailable)?;
        if self
            .0
            .borrow()
            .as_ref()
            .is_some_and(|r| r.phase.get() != Phase::Finished)
        {
            return Err(PlatformOperationError::new(
                PlatformOperationErrorKind::InvalidState,
            ));
        }
        self.0.borrow_mut().take();
        if document.pointer_lock_element().is_some() {
            return Err(rejected());
        }
        // Pointer Lock requires a transient user activation. Browsers without
        // UserActivation still enforce the requirement in requestPointerLock.
        let activation = Reflect::get(
            browser.navigator().as_ref(),
            &JsValue::from_str("userActivation"),
        )
        .ok();
        if activation
            .as_ref()
            .and_then(|v| Reflect::get(v, &JsValue::from_str("isActive")).ok())
            .and_then(|v| v.as_bool())
            == Some(false)
        {
            return Err(rejected());
        }
        let request = Reflect::get(canvas.as_ref(), &JsValue::from_str("requestPointerLock"))
            .ok()
            .and_then(|v| v.dyn_into::<Function>().ok())
            .ok_or_else(PlatformOperationError::unsupported)?;

        let phase = Rc::new(Cell::new(Phase::Pending));
        let resolve = Rc::new(RefCell::new(None));
        let settled =
            js_sys::Promise::new(&mut |resolver, _| *resolve.borrow_mut() = Some(resolver));
        let change = {
            let phase = phase.clone();
            let resolve = resolve.clone();
            let sink = sink.clone();
            let document = document.clone();
            let canvas = canvas.clone();
            Closure::wrap(Box::new(move |_event: Event| {
                if owns(&document, &canvas) {
                    match phase.get() {
                        Phase::Pending => {
                            phase.set(Phase::Active);
                            sink(NativeMouseLookEvent::Acquired);
                        }
                        Phase::Cancelled => {
                            phase.set(Phase::Releasing);
                            document.exit_pointer_lock();
                        }
                        Phase::Releasing | Phase::Active | Phase::Finished => {}
                    }
                } else {
                    match phase.get() {
                        Phase::Active => {
                            finish(&phase, &resolve);
                            sink(NativeMouseLookEvent::Lost);
                        }
                        Phase::Releasing => finish(&phase, &resolve),
                        _ => {}
                    }
                }
            }) as Box<dyn FnMut(Event)>)
        };
        let error = {
            let phase = phase.clone();
            let resolve = resolve.clone();
            let sink = sink.clone();
            Closure::wrap(Box::new(move |_event: Event| match phase.get() {
                Phase::Pending => {
                    finish(&phase, &resolve);
                    sink(NativeMouseLookEvent::Rejected);
                }
                Phase::Cancelled => finish(&phase, &resolve),
                _ => {}
            }) as Box<dyn FnMut(Event)>)
        };
        let motion = {
            let phase = phase.clone();
            let sink = sink.clone();
            let document = document.clone();
            let canvas = canvas.clone();
            Closure::wrap(Box::new(move |event: PointerEvent| {
                if event.pointer_type() != "mouse"
                    || phase.get() != Phase::Active
                    || !owns(&document, &canvas)
                {
                    return;
                }
                // Suppress only mouse movement from the owning locked canvas.
                // Pen/touch and mouse buttons/wheel still reach their ordinary routes.
                event.stop_immediate_propagation();
                if event.cancelable() {
                    event.prevent_default();
                }
                let x = f64::from(event.movement_x());
                let y = f64::from(event.movement_y());
                if x != 0.0 || y != 0.0 {
                    sink(NativeMouseLookEvent::Motion {
                        delta_x: x,
                        delta_y: y,
                    });
                }
            }) as Box<dyn FnMut(PointerEvent)>)
        };
        let timeout = {
            let phase = phase.clone();
            let sink = sink.clone();
            Closure::wrap(Box::new(move || {
                if phase.get() == Phase::Pending {
                    // Keep the cleanup listener until the browser finishes a
                    // possibly delayed grant; it will release, never deliver.
                    phase.set(Phase::Cancelled);
                    sink(NativeMouseLookEvent::Rejected);
                }
            }) as Box<dyn FnMut()>)
        };
        // RAII unregisters partial installation if any listener fails.
        let mut registration = Registration {
            id: window.id(),
            document,
            canvas,
            phase,
            resolve,
            settled,
            change,
            error,
            motion,
            timeout,
            timeout_id: None,
        };
        registration
            .document
            .add_event_listener_with_callback(
                "pointerlockchange",
                registration.change.as_ref().unchecked_ref(),
            )
            .map_err(|_| rejected())?;
        registration
            .document
            .add_event_listener_with_callback(
                "pointerlockerror",
                registration.error.as_ref().unchecked_ref(),
            )
            .map_err(|_| rejected())?;
        registration
            .canvas
            .add_event_listener_with_callback_and_bool(
                "pointermove",
                registration.motion.as_ref().unchecked_ref(),
                true,
            )
            .map_err(|_| rejected())?;
        registration.timeout_id = Some(
            browser
                .set_timeout_with_callback_and_timeout_and_arguments_0(
                    registration.timeout.as_ref().unchecked_ref(),
                    5000,
                )
                .map_err(|_| rejected())?,
        );
        // This call may throw synchronously, emit pointerlockerror later, or
        // resolve a promise. In all cases only pointerlockchange confirms.
        let phase = registration.phase.clone();
        let resolve = registration.resolve.clone();
        let canvas = registration.canvas.clone();
        let document = registration.document.clone();
        // Publish registration before invoking JS: no RefCell borrow is
        // held across a native call that might synchronously dispatch events.
        *self.0.borrow_mut() = Some(registration);
        match request.call0(canvas.as_ref()) {
            Ok(value) => {
                if let Ok(promise) = value.dyn_into::<js_sys::Promise>() {
                    // Also handles a late grant after the window/service is
                    // gone. No global capture, only release our exact canvas.
                    wasm_bindgen_futures::spawn_local(async move {
                        if wasm_bindgen_futures::JsFuture::from(promise).await.is_err() {
                            if phase.get() == Phase::Pending {
                                finish(&phase, &resolve);
                                sink(NativeMouseLookEvent::Rejected);
                            } else if phase.get() == Phase::Cancelled {
                                finish(&phase, &resolve);
                            }
                        } else if phase.get() == Phase::Cancelled {
                            if owns(&document, &canvas) {
                                phase.set(Phase::Releasing);
                                document.exit_pointer_lock();
                            } else {
                                // Promise success means the request is no
                                // longer pending, and no actual lock remains.
                                finish(&phase, &resolve);
                            }
                        }
                    });
                }
                Ok(NativeMouseLookStart::Pending)
            }
            Err(_) => {
                let registration = self.0.borrow_mut().take();
                drop(registration);
                Err(rejected())
            }
        }
    }

    pub(crate) fn end(&self, window: &Window) -> NativeMouseLookEnd {
        let registration = {
            let mut slot = self.0.borrow_mut();
            if slot.as_ref().is_none_or(|r| r.id != window.id()) {
                return Ok(());
            }
            slot.take().expect("checked owning registration")
        };
        registration.cancel();
        if registration.phase.get() != Phase::Finished {
            *self.0.borrow_mut() = Some(registration);
        }
        Ok(())
    }
}
