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

thread_local! {
    static ELEMENTS: RefCell<HashMap<PlatformViewId, HtmlElement>> = RefCell::new(HashMap::new());
}

pub(crate) fn created_element(id: PlatformViewId) -> Option<HtmlElement> {
    ELEMENTS.with(|entries| entries.borrow().get(&id).cloned())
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
    element: HtmlElement,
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
                let result = if view_type == HTML_TAG_VIEW_TYPE
                    || view_type.starts_with("incular.html.tag:")
                {
                    let (tag, visible, transparent) = match creation_params.as_slice() {
                        [0, visible, transparent, tag @ ..] => {
                            (tag, *visible != 0, *transparent != 0)
                        }
                        raw => (raw, true, false),
                    };
                    std::str::from_utf8(tag)
                        .map_err(|_| JsValue::from_str("invalid HTML tag encoding"))
                        .and_then(|tag| {
                            DomView::new(
                                tag,
                                id,
                                matches!(layout_direction, incular_widgets::TextDirection::Rtl),
                                visible,
                                transparent,
                            )
                        })
                        .map_err(|error| {
                            PlatformOperationError::with_context(
                                PlatformOperationErrorKind::RejectedByPlatform,
                                error
                                    .as_string()
                                    .unwrap_or_else(|| "HTML element creation failed".into()),
                            )
                        })
                } else {
                    Err(PlatformOperationError::unsupported())
                };
                Some(match result {
                    Ok(view) => {
                        ELEMENTS.with(|entries| {
                            entries.borrow_mut().insert(id, view.element.clone());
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
                    .map(|view| view.element.clone());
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
    fn new(
        tag: &str,
        id: PlatformViewId,
        rtl: bool,
        visible: bool,
        transparent: bool,
    ) -> Result<Self, JsValue> {
        let doc =
            super::document().ok_or_else(|| JsValue::from_str("browser document unavailable"))?;
        let create = |tag| {
            doc.create_element(tag)?
                .dyn_into::<HtmlElement>()
                .map_err(JsValue::from)
        };
        let clip = create("div")?;
        let slot = create("div")?;
        let element = create(tag)?;
        clip.set_attribute("style", "position:fixed;overflow:hidden;display:none;")?;
        slot.set_attribute("style", "position:absolute;")?;
        element.set_attribute("data-incular-platform-view", &id.0.to_string())?;
        element.set_attribute("dir", if rtl { "rtl" } else { "ltr" })?;
        element.style().set_property("width", "100%")?;
        element.style().set_property("height", "100%")?;
        if transparent {
            clip.style().set_property("pointer-events", "none")?;
        }
        slot.append_child(&element)?;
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
