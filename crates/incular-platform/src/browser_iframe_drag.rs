//! Keeps an embedded frame from stealing a preview divider's pointer drag.

/// A scoped suspension of iframe pointer events in the current browser
/// document. Dropping the last active guard restores the original styles.
/// No iframe is affected on a native host.
#[must_use]
pub struct BrowserIframeDragGuard {
    #[cfg(target_arch = "wasm32")]
    active: bool,
}

/// Suppresses pointer events on the browser document's currently mounted
/// iframes for the duration of a preview divider drag.
pub fn suppress_browser_iframe_pointer_events() -> BrowserIframeDragGuard {
    BrowserIframeDragGuard {
        #[cfg(target_arch = "wasm32")]
        active: browser::acquire(),
    }
}

#[cfg(target_arch = "wasm32")]
impl Drop for BrowserIframeDragGuard {
    fn drop(&mut self) {
        if self.active {
            browser::release();
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod browser {
    use std::cell::RefCell;

    use wasm_bindgen::JsCast;
    use web_sys::{CssStyleDeclaration, HtmlElement};

    const PROPERTY: &str = "pointer-events";

    struct OriginalStyle {
        style: CssStyleDeclaration,
        value: String,
        priority: String,
    }

    #[derive(Default)]
    struct Suspension {
        leases: usize,
        original: Vec<OriginalStyle>,
    }

    thread_local! {
        static SUSPENSION: RefCell<Suspension> = RefCell::default();
    }

    pub(super) fn acquire() -> bool {
        let Some(document) = web_sys::window().and_then(|window| window.document()) else {
            return false;
        };
        SUSPENSION.with_borrow_mut(|state| {
            if state.leases == 0 {
                let Ok(frames) = document.query_selector_all("iframe") else {
                    return false;
                };
                for index in 0..frames.length() {
                    let Some(frame) = frames
                        .item(index)
                        .and_then(|node| node.dyn_into::<HtmlElement>().ok())
                    else {
                        continue;
                    };
                    let style = frame.style();
                    let Ok(value) = style.get_property_value(PROPERTY) else {
                        continue;
                    };
                    let priority = style.get_property_priority(PROPERTY);
                    if style
                        .set_property_with_priority(PROPERTY, "none", "important")
                        .is_ok()
                    {
                        state.original.push(OriginalStyle {
                            style,
                            value,
                            priority,
                        });
                    }
                }
            }
            state.leases += 1;
            true
        })
    }

    pub(super) fn release() {
        let original = SUSPENSION.with_borrow_mut(|state| {
            state.leases -= 1;
            if state.leases == 0 {
                std::mem::take(&mut state.original)
            } else {
                Vec::new()
            }
        });
        for OriginalStyle {
            style,
            value,
            priority,
        } in original
        {
            if value.is_empty() {
                let _ = style.remove_property(PROPERTY);
            } else {
                let _ = style.set_property_with_priority(PROPERTY, &value, &priority);
            }
        }
    }
}
