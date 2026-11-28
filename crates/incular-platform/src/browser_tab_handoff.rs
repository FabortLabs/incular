//! Keep a browser Tab's real default action available at an explicit route
//! exit while retaining the host's ordinary prevention policy for other keys.

use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use web_sys::{HtmlElement, KeyboardEvent};

struct PendingTab {
    event: KeyboardEvent,
    restore_host_default: Option<bool>,
    released: bool,
}

struct Decision {
    pending: RefCell<Option<PendingTab>>,
    set_host_prevents_default: Box<dyn Fn(bool)>,
}

impl Decision {
    fn begin(&self, event: &KeyboardEvent, restore_host_default: Option<bool>) -> bool {
        let mut pending = self.pending.borrow_mut();
        if pending.is_some() {
            return false;
        }
        *pending = Some(PendingTab {
            event: event.clone(),
            restore_host_default,
            released: false,
        });
        true
    }

    fn finish(&self, event: &KeyboardEvent) {
        let pending = {
            let mut pending = self.pending.borrow_mut();
            if pending
                .as_ref()
                .is_none_or(|pending| &pending.event != event)
            {
                return;
            }
            pending.take().expect("matching Tab")
        };
        self.complete(pending);
    }

    fn complete(&self, pending: PendingTab) {
        if let Some(old) = pending.restore_host_default {
            (self.set_host_prevents_default)(old);
        }
        if !pending.released {
            pending.event.prevent_default();
        }
    }
}

/// Browser adapter for a canvas and its forwarded editor/semantics keys.
/// The shared host must call `release` synchronously for this window when
/// the retained Tab dispatcher explicitly yields its sequential traversal.
pub struct DomTabHandoffGate {
    canvas: HtmlElement,
    decision: Rc<Decision>,
    capture: Closure<dyn FnMut(KeyboardEvent)>,
    bubble: Closure<dyn FnMut(KeyboardEvent)>,
}

impl DomTabHandoffGate {
    pub fn install(
        canvas: HtmlElement,
        host_prevents_default: impl Fn() -> bool + 'static,
        set_host_prevents_default: impl Fn(bool) + 'static,
    ) -> Result<Self, JsValue> {
        let decision = Rc::new(Decision {
            pending: RefCell::new(None),
            set_host_prevents_default: Box::new(set_host_prevents_default),
        });
        let capture = Closure::<dyn FnMut(KeyboardEvent)>::new({
            let decision = decision.clone();
            move |event: KeyboardEvent| {
                if event.default_prevented() || !is_tab(&event) {
                    return;
                }
                if !decision.begin(&event, Some(host_prevents_default())) {
                    // A textarea or semantic element is already forwarding
                    // a synthetic copy. It owns the original browser default.
                    return;
                }
                (decision.set_host_prevents_default)(false);
                // The bubble listener usually settles immediately. Restore
                // the host flag even if someone stops event propagation.
                let decide = decision.clone();
                let pending = event.clone();
                let later = Closure::once_into_js(move || decide.finish(&pending));
                if web_sys::window().is_none_or(|window| {
                    window
                        .set_timeout_with_callback_and_timeout_and_arguments_0(
                            later.unchecked_ref(),
                            0,
                        )
                        .is_err()
                }) {
                    decision.finish(&event);
                }
            }
        });
        let bubble = Closure::<dyn FnMut(KeyboardEvent)>::new({
            let decision = decision.clone();
            move |event: KeyboardEvent| decision.finish(&event)
        });
        let gate = Self {
            canvas,
            decision,
            capture,
            bubble,
        };
        gate.canvas.add_event_listener_with_callback_and_bool(
            "keydown",
            gate.capture.as_ref().unchecked_ref(),
            true,
        )?;
        gate.canvas
            .add_event_listener_with_callback("keydown", gate.bubble.as_ref().unchecked_ref())?;
        Ok(gate)
    }

    #[must_use]
    pub fn owns_canvas(&self, canvas: &HtmlElement) -> bool {
        self.canvas == *canvas
    }

    /// Gives the current event's real default action back to the browser.
    pub fn release(&self) {
        if let Some(event) = self.decision.pending.borrow_mut().as_mut() {
            event.released = true;
        }
    }

    /// Handles a Tab delivered to a companion DOM element, without replacing
    /// the browser default of that original event with a synthetic event.
    /// Returns false when the caller should use its ordinary forwarding path.
    pub fn forward(&self, event: &KeyboardEvent, dispatch: impl FnOnce()) -> bool {
        if event.default_prevented() || !is_tab(event) || !self.decision.begin(event, None) {
            return false;
        }
        struct Finish<'a>(&'a Decision, &'a KeyboardEvent);

        impl Drop for Finish<'_> {
            fn drop(&mut self) {
                self.0.finish(self.1);
            }
        }

        let _finish = Finish(&self.decision, event);
        dispatch();
        let released = self
            .decision
            .pending
            .borrow()
            .as_ref()
            .is_some_and(|pending| pending.released);
        if released
            && let Some(active) = self
                .canvas
                .owner_document()
                .and_then(|document| document.active_element())
            && event.target().as_ref() == Some(active.unchecked_ref())
        {
            // The IME textarea and screen-reader DOM live elsewhere in the
            // document. Start the browser's default Tab from the actual
            // embedding surface, not from the companion's DOM location.
            let _ = self.canvas.focus();
        }
        true
    }
}

impl Drop for DomTabHandoffGate {
    fn drop(&mut self) {
        let _ = self.canvas.remove_event_listener_with_callback_and_bool(
            "keydown",
            self.capture.as_ref().unchecked_ref(),
            true,
        );
        let _ = self
            .canvas
            .remove_event_listener_with_callback("keydown", self.bubble.as_ref().unchecked_ref());
        let pending = self.decision.pending.borrow_mut().take();
        if let Some(pending) = pending {
            self.decision.complete(pending);
        }
    }
}

fn is_tab(event: &KeyboardEvent) -> bool {
    event.type_() == "keydown"
        && event.key() == "Tab"
        && !event.ctrl_key()
        && !event.alt_key()
        && !event.meta_key()
        && !event.is_composing()
}
