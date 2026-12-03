//! Browser elements positioned above the WGPU canvas by the platform-view host.
use std::{cell::RefCell, collections::HashMap};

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

#[derive(Default)]
pub(crate) struct DomViews {
    views: RefCell<HashMap<(WindowId, PlatformViewId), DomView>>,
}

struct DomView {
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
                let result = if view_type == HTML_TAG_VIEW_TYPE {
                    std::str::from_utf8(creation_params)
                        .map_err(|_| JsValue::from_str("invalid HTML tag encoding"))
                        .and_then(|tag| {
                            DomView::new(
                                tag,
                                id,
                                matches!(layout_direction, incular_widgets::TextDirection::Rtl),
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
                        self.views.borrow_mut().insert(key, view);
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
                if let Some(view) = self.views.borrow().get(&key) {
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
                if let Some(view) = removed {
                    view.clip.remove();
                }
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
        for view in removed {
            view.clip.remove();
        }
    }
}

impl DomView {
    fn new(tag: &str, id: PlatformViewId, rtl: bool) -> Result<Self, JsValue> {
        let doc =
            super::document().ok_or_else(|| JsValue::from_str("browser document unavailable"))?;
        let body = doc
            .body()
            .ok_or_else(|| JsValue::from_str("browser document has no body"))?;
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
        element.set_attribute(
            "style",
            "display:block;width:100%;height:100%;box-sizing:border-box;",
        )?;
        slot.append_child(&element)?;
        clip.append_child(&slot)?;
        body.append_child(&clip)?;
        Ok(Self {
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
        if !show {
            return clip_style.set_property("display", "none");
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
        clip_style.set_property("display", "block")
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
