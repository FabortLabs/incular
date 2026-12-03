//! Browser elements positioned above the WGPU canvas by the platform-view host.
use std::{cell::RefCell, collections::HashMap, rc::Rc};

use incular_core::Rect;
use incular_platform::{
    PlatformOperationError, PlatformOperationErrorKind, PlatformViewCommand,
    PlatformViewCreationError, PlatformViewHostEvent, PlatformViewId,
};
use wasm_bindgen::{JsCast as _, JsValue};
use web_sys::{CssStyleDeclaration, HtmlElement};
use winit::{
    platform::web::WindowExtWebSys as _,
    window::{Window, WindowId},
};

pub(crate) const HTML_TAG_VIEW_TYPE: &str = "incular.html.tag";
pub(crate) const HTML_FACTORY_VIEW_TYPE: &str = "incular.html.factory:";

type Factory = dyn Fn(PlatformViewId, Option<&serde_json::Value>) -> Result<HtmlElement, JsValue>;

thread_local! {
    static ELEMENTS: RefCell<HashMap<PlatformViewId, HtmlElement>> = RefCell::new(HashMap::new());
    static FACTORIES: RefCell<HashMap<String, Rc<Factory>>> = RefCell::new(HashMap::new());
    static LIVE_ELEMENTS: js_sys::WeakSet<HtmlElement> = js_sys::WeakSet::new_typed();
}

pub(crate) fn register_factory(name: String, factory: Rc<Factory>) -> bool {
    FACTORIES.with(|factories| match factories.borrow_mut().entry(name) {
        std::collections::hash_map::Entry::Vacant(entry) => {
            entry.insert(factory);
            true
        }
        std::collections::hash_map::Entry::Occupied(_) => false,
    })
}

pub(crate) fn created_element(id: PlatformViewId) -> Option<HtmlElement> {
    ELEMENTS.with(|entries| entries.borrow().get(&id).cloned())
}

pub(crate) fn semantic_slot_id(id: u64) -> String {
    format!("incular-platform-slot-{id}")
}

#[derive(Default)]
pub(crate) struct DomViews {
    views: RefCell<HashMap<(WindowId, PlatformViewId), Rc<DomView>>>,
}

struct DomView {
    id: PlatformViewId,
    visible: bool,
    clip: HtmlElement,
    slot: HtmlElement,
    element: LiveElement,
}

struct LiveElement {
    node: HtmlElement,
}

impl LiveElement {
    fn reserve(node: HtmlElement) -> Option<Self> {
        LIVE_ELEMENTS.with(|entries| {
            if node.is_connected() || entries.has(&node) {
                None
            } else {
                entries.add(&node);
                Some(Self { node })
            }
        })
    }
}

impl Drop for LiveElement {
    fn drop(&mut self) {
        let _ = LIVE_ELEMENTS.try_with(|entries| entries.delete(&self.node));
    }
}

impl DomViews {
    pub(crate) fn apply(
        &self,
        window: &Window,
        command: &PlatformViewCommand,
    ) -> Option<PlatformViewHostEvent> {
        let id = command.id();
        let key = (window.id(), id);
        match command {
            PlatformViewCommand::Create {
                view_type,
                creation_params,
                layout_direction,
                ..
            } => {
                if self.views.borrow().contains_key(&key) {
                    return Some(PlatformViewHostEvent::Created(id));
                }
                let result = DomView::create(
                    id,
                    view_type,
                    creation_params,
                    *layout_direction == incular_widgets::TextDirection::Rtl,
                );
                Some(match result {
                    Ok(view) => {
                        ELEMENTS.with(|entries| {
                            entries.borrow_mut().insert(id, view.element.node.clone());
                        });
                        self.views.borrow_mut().insert(key, Rc::new(view));
                        PlatformViewHostEvent::Created(id)
                    }
                    Err(error) => {
                        PlatformViewHostEvent::CreationFailed(PlatformViewCreationError {
                            id,
                            error,
                        })
                    }
                })
            }
            PlatformViewCommand::Place {
                bounds,
                visible_bounds,
                visible,
                ..
            } => {
                let view = self.views.borrow().get(&key).cloned();
                if let Some(view) = view {
                    let _ = view.place(window, *bounds, *visible_bounds, *visible);
                }
                None
            }
            PlatformViewCommand::SetDirection { direction, .. } => {
                let element = self
                    .views
                    .borrow()
                    .get(&key)
                    .map(|view| view.element.node.clone());
                if let Some(element) = element {
                    let _ = element.set_attribute(
                        "dir",
                        if *direction == incular_widgets::TextDirection::Rtl {
                            "rtl"
                        } else {
                            "ltr"
                        },
                    );
                }
                None
            }
            PlatformViewCommand::Dispose { .. } => {
                let removed = self.views.borrow_mut().remove(&key);
                drop(removed);
                None
            }
            // The DOM receives native pointer events in its own elements;
            // dispatching synthetic copies would duplicate input.
            _ => None,
        }
    }

    pub(crate) fn remove_window(&self, window: WindowId) {
        let removed: Vec<_> = self
            .views
            .borrow_mut()
            .extract_if(|(owner, _), _| *owner == window)
            .map(|(_, view)| view)
            .collect();
        drop(removed);
    }
}

impl DomView {
    fn create(
        id: PlatformViewId,
        view_type: &str,
        params: &[u8],
        rtl: bool,
    ) -> Result<Self, PlatformOperationError> {
        let (value, visible, transparent) = match params {
            [0, visible, transparent, value @ ..] => (value, *visible != 0, *transparent != 0),
            raw => (raw, true, false),
        };
        let doc = super::document().ok_or_else(PlatformOperationError::unavailable)?;
        let result =
            if view_type == HTML_TAG_VIEW_TYPE || view_type.starts_with("incular.html.tag:") {
                std::str::from_utf8(value)
                    .map_err(|_| JsValue::from_str("invalid HTML tag encoding"))
                    .and_then(|tag| {
                        doc.create_element(tag)?
                            .dyn_into::<HtmlElement>()
                            .map_err(JsValue::from)
                    })
            } else if let Some(name) = view_type
                .strip_prefix(HTML_FACTORY_VIEW_TYPE)
                .and_then(|parts| parts.splitn(3, ':').nth(2))
            {
                let factory = FACTORIES
                    .with(|factories| factories.borrow().get(name).cloned())
                    .ok_or_else(PlatformOperationError::unsupported)?;
                let parameters = if value.is_empty() {
                    Ok(None)
                } else {
                    serde_json::from_slice(value)
                        .map(Some)
                        .map_err(|_| JsValue::from_str("invalid HTML creation parameters"))
                };
                parameters.and_then(|parameters| factory(id, parameters.as_ref()))
            } else {
                return Err(PlatformOperationError::unsupported());
            };
        let element = LiveElement::reserve(result.map_err(creation_error)?).ok_or_else(|| {
            PlatformOperationError::with_context(
                PlatformOperationErrorKind::InvalidState,
                "factory must return a new detached HTML element",
            )
        })?;
        Self::new(doc, element, id, rtl, visible, transparent).map_err(creation_error)
    }

    fn new(
        doc: web_sys::Document,
        element: LiveElement,
        id: PlatformViewId,
        rtl: bool,
        visible: bool,
        transparent: bool,
    ) -> Result<Self, JsValue> {
        let create = |tag| {
            doc.create_element(tag)?
                .dyn_into::<HtmlElement>()
                .map_err(JsValue::from)
        };
        let clip = create("div")?;
        let slot = create("div")?;
        clip.set_attribute("style", "position:fixed;overflow:hidden;display:none;")?;
        slot.set_attribute("style", "position:absolute;")?;
        slot.set_id(&semantic_slot_id(id.0));
        element
            .node
            .set_attribute("data-incular-platform-view", &id.0.to_string())?;
        element
            .node
            .set_attribute("dir", if rtl { "rtl" } else { "ltr" })?;
        let style = element.node.style();
        for dimension in ["width", "height"] {
            if style.get_property_value(dimension)?.is_empty() {
                style.set_property(dimension, "100%")?;
            }
        }
        if transparent {
            clip.style().set_property("pointer-events", "none")?;
        }
        slot.append_child(&element.node)?;
        clip.append_child(&slot)?;
        Ok(Self {
            id,
            visible,
            clip,
            slot,
            element,
        })
    }

    fn place(
        &self,
        window: &Window,
        bounds: Rect,
        visible: Rect,
        show: bool,
    ) -> Result<(), JsValue> {
        let clip_style = self.clip.style();
        if !show || !self.visible {
            clip_style.set_property("display", "none")?;
            return self.attach();
        }
        let canvas = window
            .canvas()
            .ok_or_else(|| JsValue::from_str("window canvas unavailable"))?;
        let css = canvas.get_bounding_client_rect();
        let slot_style = self.slot.style();
        set_box(
            &clip_style,
            css.x() + f64::from(visible.origin.x),
            css.y() + f64::from(visible.origin.y),
            f64::from(visible.size.width),
            f64::from(visible.size.height),
        )?;
        set_box(
            &slot_style,
            f64::from(bounds.origin.x - visible.origin.x),
            f64::from(bounds.origin.y - visible.origin.y),
            f64::from(bounds.size.width),
            f64::from(bounds.size.height),
        )?;
        clip_style.set_property("display", "block")?;
        self.attach()
    }

    fn attach(&self) -> Result<(), JsValue> {
        if !self.clip.is_connected() {
            let body = super::document()
                .and_then(|doc| doc.body())
                .ok_or_else(|| JsValue::from_str("browser document has no body"))?;
            body.append_child(&self.clip)?;
        }
        Ok(())
    }
}

impl Drop for DomView {
    fn drop(&mut self) {
        let _ = ELEMENTS.try_with(|entries| {
            entries.borrow_mut().remove(&self.id);
        });
        self.clip.remove();
    }
}

fn creation_error(error: JsValue) -> PlatformOperationError {
    PlatformOperationError::with_context(
        PlatformOperationErrorKind::RejectedByPlatform,
        error
            .as_string()
            .unwrap_or_else(|| "HTML element creation failed".into()),
    )
}

fn set_box(
    style: &CssStyleDeclaration,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
) -> Result<(), JsValue> {
    for (name, value) in [
        ("left", x),
        ("top", y),
        ("width", width),
        ("height", height),
    ] {
        style.set_property(name, &format!("{value}px"))?;
    }
    Ok(())
}
