//! Flutter's browser context-menu protocol.

use serde_json::Value;

use crate::flutter_platform_channel::{
    FlutterPlatformChannelError, FlutterPlatformMessenger, invoke_optional_json,
};

/// Retains the browser selection owned by one canvas. A native runtime
/// without such a host leaves the framework toolbar in charge.
pub trait BrowserSelection {
    fn menu_enabled(&self) -> bool;
    fn select_text(&mut self, text: &str, position: incular_core::Offset);
    fn clear(&mut self);
}

/// Controls the browser's context menu for one mounted view. The enabled
/// value reflects completed calls, not unrelated listeners installed by
/// JavaScript outside the view.
pub struct BrowserContextMenu<M> {
    messenger: M,
    enabled: bool,
}

impl<M: FlutterPlatformMessenger> BrowserContextMenu<M> {
    pub const CHANNEL: &str = "flutter/contextmenu";

    #[must_use]
    pub const fn new(messenger: M) -> Self {
        Self {
            messenger,
            enabled: true,
        }
    }

    #[must_use]
    pub const fn enabled(&self) -> bool {
        self.enabled
    }

    /// # Panics
    /// Asserts in debug builds on non-browser targets.
    pub async fn disable_context_menu(
        &mut self,
    ) -> Result<(), FlutterPlatformChannelError<M::Error>> {
        self.set_enabled(false).await
    }

    /// # Panics
    /// Asserts in debug builds on non-browser targets.
    pub async fn enable_context_menu(
        &mut self,
    ) -> Result<(), FlutterPlatformChannelError<M::Error>> {
        self.set_enabled(true).await
    }

    async fn set_enabled(
        &mut self,
        enabled: bool,
    ) -> Result<(), FlutterPlatformChannelError<M::Error>> {
        #[cfg(not(target_arch = "wasm32"))]
        debug_assert!(false, "This has no effect on platforms other than web.");
        invoke_optional_json(
            &mut self.messenger,
            Self::CHANNEL,
            if enabled {
                "enableContextMenu"
            } else {
                "disableContextMenu"
            },
            Value::Null,
        )
        .await?;
        self.enabled = enabled;
        Ok(())
    }
}

#[cfg(target_arch = "wasm32")]
mod dom {
    use std::{
        cell::{Cell, RefCell},
        future::{Future, ready},
        rc::Rc,
    };

    use wasm_bindgen::{JsCast, JsValue, closure::Closure};
    use web_sys::{Element, Event, EventTarget, Selection};

    use super::{BrowserContextMenu, BrowserSelection, FlutterPlatformMessenger};
    use crate::message_codecs::{JsonMethodCodec, JsonMethodCodecError};

    #[derive(Debug, thiserror::Error)]
    pub enum DomContextMenuError {
        #[error(transparent)]
        Codec(#[from] JsonMethodCodecError),
        #[error("could not modify the browser context-menu listener: {0:?}")]
        Dom(JsValue),
    }

    const DISABLED: &str = "data-incular-browser-menu-disabled";
    const PROJECTED: &str = "data-incular-browser-selection-projected";

    /// Presents canvas-owned text to the browser's native Copy menu.
    /// It never clears text selected by another canvas or by the host page.
    pub struct DomBrowserSelection {
        canvas: Element,
        node: Rc<RefCell<Option<Element>>>,
        gate: Option<BrowserMenuDefaultGate>,
    }

    /// Winit's single prevent-default switch also controls wheel and keyboard
    /// input. Open it for exactly one eligible contextmenu event, not the
    /// whole lifetime of the web canvas.
    struct BrowserMenuDefaultGate {
        canvas: Element,
        enter: Closure<dyn FnMut(Event)>,
        leave: Closure<dyn FnMut(Event)>,
        restore: Rc<dyn Fn()>,
    }

    impl Drop for BrowserMenuDefaultGate {
        fn drop(&mut self) {
            let _ = self.canvas.remove_event_listener_with_callback_and_bool(
                "contextmenu",
                self.enter.as_ref().unchecked_ref(),
                true,
            );
            let _ = self.canvas.remove_event_listener_with_callback(
                "contextmenu",
                self.leave.as_ref().unchecked_ref(),
            );
            (self.restore)();
        }
    }

    impl DomBrowserSelection {
        #[must_use]
        pub fn new(canvas: Element) -> Self {
            Self {
                canvas,
                node: Rc::new(RefCell::new(None)),
                gate: None,
            }
        }

        /// Lets a host with an all-events default-prevention switch keep its
        /// ordinary input policy without blocking selected text's browser menu.
        pub fn gate_host_context_menu(
            &mut self,
            prevents_default: impl Fn() -> bool + 'static,
            set_prevents_default: impl Fn(bool) + 'static,
        ) -> Result<(), DomContextMenuError> {
            self.gate = None;
            let previous = Rc::new(Cell::new(None));
            let set = Rc::new(set_prevents_default);
            let restore: Rc<dyn Fn()> = Rc::new({
                let previous = Rc::clone(&previous);
                let set = Rc::clone(&set);
                move || {
                    if let Some(value) = previous.take() {
                        set(value);
                    }
                }
            });
            let enter = Closure::<dyn FnMut(Event)>::new({
                let canvas = self.canvas.clone();
                let projected = Rc::clone(&self.node);
                let restore = Rc::clone(&restore);
                move |event: Event| {
                    if event.default_prevented()
                        || canvas.has_attribute(DISABLED)
                        || !canvas.has_attribute(PROJECTED)
                        || !projected
                            .borrow()
                            .as_ref()
                            .is_some_and(|node| owned_selection(node).is_some())
                        || previous.get().is_some()
                    {
                        return;
                    }
                    let Some(window) = canvas.owner_document().and_then(|doc| doc.default_view())
                    else {
                        return;
                    };
                    previous.set(Some(prevents_default()));
                    set(false);
                    // Normally the late bubble listener restores immediately.
                    // A stopped propagation still restores after this event.
                    let cleanup = Rc::clone(&restore);
                    let later = Closure::once_into_js(move || cleanup());
                    if window
                        .set_timeout_with_callback_and_timeout_and_arguments_0(
                            later.unchecked_ref(),
                            0,
                        )
                        .is_err()
                    {
                        restore();
                    }
                }
            });
            let leave = Closure::<dyn FnMut(Event)>::new({
                let restore = Rc::clone(&restore);
                move |_| restore()
            });
            self.canvas
                .add_event_listener_with_callback_and_bool(
                    "contextmenu",
                    enter.as_ref().unchecked_ref(),
                    true,
                )
                .map_err(DomContextMenuError::Dom)?;
            let gate = BrowserMenuDefaultGate {
                canvas: self.canvas.clone(),
                enter,
                leave,
                restore,
            };
            self.canvas
                .add_event_listener_with_callback(
                    "contextmenu",
                    gate.leave.as_ref().unchecked_ref(),
                )
                .map_err(DomContextMenuError::Dom)?;
            self.gate = Some(gate);
            Ok(())
        }

        fn dom_select(
            &mut self,
            text: &str,
            position: incular_core::Offset,
        ) -> Result<(), JsValue> {
            let document = self.canvas.owner_document().ok_or(JsValue::NULL)?;
            let window = document.default_view().ok_or(JsValue::NULL)?;
            let selection = window.get_selection()?.ok_or(JsValue::NULL)?;
            let retained = self.node.borrow().clone();
            let node = if let Some(node) = retained {
                node
            } else {
                let node = document.create_element("span")?;
                node.set_attribute("aria-hidden", "true")?;
                node.set_attribute("data-incular-browser-selection", "")?;
                document.body().ok_or(JsValue::NULL)?.append_child(&node)?;
                *self.node.borrow_mut() = Some(node.clone());
                node
            };
            let rect = self.canvas.get_bounding_client_rect();
            let x = if position.x.is_finite() {
                f64::from(position.x)
            } else {
                0.
            };
            let y = if position.y.is_finite() {
                f64::from(position.y)
            } else {
                0.
            };
            node.set_attribute("style", &format!(concat!(
                "position:fixed;top:{}px;left:{}px;opacity:0;color:transparent;user-select:text;",
                "-webkit-user-select:text;pointer-events:none;white-space:pre-wrap;z-index:-1;",
            ), rect.top() + y - 6., rect.left() + x - 2.))?;
            node.set_text_content(Some(text));
            let range = document.create_range()?;
            range.select_node_contents(&node)?;
            selection.remove_all_ranges()?;
            selection.add_range(&range)?;
            self.canvas.set_attribute(PROJECTED, "")
        }
    }

    impl BrowserSelection for DomBrowserSelection {
        fn menu_enabled(&self) -> bool {
            !self.canvas.has_attribute(DISABLED)
        }

        fn select_text(&mut self, text: &str, position: incular_core::Offset) {
            if text.is_empty() || self.dom_select(text, position).is_err() {
                self.clear();
            }
        }

        fn clear(&mut self) {
            let _ = self.canvas.remove_attribute(PROJECTED);
            let Some(node) = self.node.borrow_mut().take() else {
                return;
            };
            if let Some(selection) = owned_selection(&node) {
                let _ = selection.remove_all_ranges();
            }
            node.remove();
        }
    }

    fn owned_selection(node: &Element) -> Option<Selection> {
        let selection = node
            .owner_document()?
            .default_view()?
            .get_selection()
            .ok()??;
        (node.contains(selection.anchor_node().as_ref())
            && node.contains(selection.focus_node().as_ref()))
        .then_some(selection)
    }

    impl Drop for DomBrowserSelection {
        fn drop(&mut self) {
            self.clear();
        }
    }

    /// DOM implementation of the Flutter context-menu channel. It affects
    /// just its associated view element and leaves sibling page content alone.
    pub struct DomContextMenuMessenger {
        element: EventTarget,
        blocker: Option<Closure<dyn FnMut(Event)>>,
    }

    impl DomContextMenuMessenger {
        #[must_use]
        pub fn new(element: EventTarget) -> Self {
            Self {
                element,
                blocker: None,
            }
        }

        fn set_enabled(&mut self, enabled: bool) -> Result<(), DomContextMenuError> {
            if enabled {
                if let Some(blocker) = self.blocker.as_ref() {
                    self.element
                        .remove_event_listener_with_callback(
                            "contextmenu",
                            blocker.as_ref().unchecked_ref(),
                        )
                        .map_err(DomContextMenuError::Dom)?;
                    self.blocker = None;
                }
            } else if self.blocker.is_none() {
                let blocker = Closure::wrap(
                    Box::new(|event: Event| event.prevent_default()) as Box<dyn FnMut(Event)>
                );
                self.element
                    .add_event_listener_with_callback(
                        "contextmenu",
                        blocker.as_ref().unchecked_ref(),
                    )
                    .map_err(DomContextMenuError::Dom)?;
                self.blocker = Some(blocker);
            }
            if let Some(canvas) = self.element.dyn_ref::<Element>() {
                if enabled {
                    canvas
                        .remove_attribute(DISABLED)
                        .map_err(DomContextMenuError::Dom)?;
                } else {
                    canvas
                        .set_attribute(DISABLED, "")
                        .map_err(DomContextMenuError::Dom)?;
                }
            }
            Ok(())
        }

        fn handle(
            &mut self,
            channel: &'static str,
            payload: Option<&[u8]>,
        ) -> Result<Option<Vec<u8>>, DomContextMenuError> {
            if channel != BrowserContextMenu::<Self>::CHANNEL {
                return Ok(None);
            }
            let call = JsonMethodCodec::decode_method_call(
                payload.ok_or(JsonMethodCodecError::InvalidMethodCall)?,
            )?;
            let enabled = match call.method.as_str() {
                "disableContextMenu" => false,
                "enableContextMenu" => true,
                _ => return Ok(None),
            };
            self.set_enabled(enabled)?;
            Ok(Some(JsonMethodCodec::encode_success_envelope(
                &serde_json::Value::Bool(true),
            )?))
        }
    }

    impl Drop for DomContextMenuMessenger {
        fn drop(&mut self) {
            let _ = self.set_enabled(true);
        }
    }

    impl FlutterPlatformMessenger for DomContextMenuMessenger {
        type Error = DomContextMenuError;

        fn send_platform_message(
            &mut self,
            channel: &'static str,
            payload: Option<Vec<u8>>,
        ) -> impl Future<Output = Result<Option<Vec<u8>>, Self::Error>> {
            ready(self.handle(channel, payload.as_deref()))
        }
    }
}

#[cfg(target_arch = "wasm32")]
pub use dom::{DomBrowserSelection, DomContextMenuError, DomContextMenuMessenger};
