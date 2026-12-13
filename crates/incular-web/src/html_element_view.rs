use std::rc::Rc;

use incular_widgets::{PlatformViewHitTestBehavior, PlatformViewId, Widget};
use serde_json::Value;

#[cfg(target_arch = "wasm32")]
use incular_widgets::{Directionality, PlatformViewLink, PlatformViewSurface, TextDirection};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::JsValue;
#[cfg(target_arch = "wasm32")]
use web_sys::HtmlElement;

#[cfg(target_arch = "wasm32")]
use crate::dom_views::{HTML_FACTORY_VIEW_TYPE, HTML_TAG_VIEW_TYPE, created_element};

/// Registers a browser factory for [HtmlElementView::new].
///
/// The factory receives the reserved view ID and optional JSON creation
/// parameters. Return a new, detached element for each call. Registering
/// the same view type twice returns false without replacing its factory.
#[cfg(target_arch = "wasm32")]
pub fn register_view_factory(
    view_type: impl Into<String>,
    factory: impl Fn(PlatformViewId, Option<&Value>) -> Result<HtmlElement, JsValue> + 'static,
) -> bool {
    crate::dom_views::register_factory(view_type.into(), Rc::new(factory))
}

#[derive(Clone)]
enum HtmlViewSource {
    Tag(String),
    Registered(String),
}

/// An HTML element embedded above the Incular browser canvas.
///
/// The widget reserves layout using the surrounding constraints. It does
/// not paint into the WGPU surface. Browser hosts cannot interleave canvas
/// draws above this element, and translucent DOM input is not supported.
/// The descriptor is portable; mounting it outside a browser reports an
/// unsupported-widget error without creating a platform view.
#[derive(Clone)]
pub struct HtmlElementView {
    source: HtmlViewSource,
    creation_params: Option<Value>,
    visible: bool,
    hit_test_behavior: PlatformViewHitTestBehavior,
    #[cfg(target_arch = "wasm32")]
    on_element_created: Option<Rc<dyn Fn(HtmlElement)>>,
    on_platform_view_created: Option<Rc<dyn Fn(PlatformViewId)>>,
}

impl HtmlElementView {
    /// Creates a view using a browser factory registered for this type.
    #[must_use]
    pub fn new(view_type: impl Into<String>) -> Self {
        Self::from_source(HtmlViewSource::Registered(view_type.into()))
    }

    /// Flutter `HtmlElementView.fromTagName`, for a built-in HTML tag.
    #[must_use]
    pub fn from_tag_name(tag: impl Into<String>) -> Self {
        Self::from_source(HtmlViewSource::Tag(tag.into()))
    }

    fn from_source(source: HtmlViewSource) -> Self {
        Self {
            source,
            creation_params: None,
            visible: true,
            hit_test_behavior: PlatformViewHitTestBehavior::Opaque,
            #[cfg(target_arch = "wasm32")]
            on_element_created: None,
            on_platform_view_created: None,
        }
    }

    /// JSON parameters forwarded to a registered factory at creation.
    /// Built-in tag views only use their tag name.
    #[must_use]
    pub fn creation_params(mut self, params: Value) -> Self {
        self.creation_params = Some(params);
        self
    }

    /// Whether this element should occupy visible DOM space. Invisible
    /// elements are still created and disposed, and still receive callbacks.
    #[must_use]
    pub fn is_visible(mut self, visible: bool) -> Self {
        self.visible = visible;
        self
    }

    /// The pointer policy for the embedded element. A transparent view
    /// lets DOM pointer input reach the canvas underneath it.
    #[must_use]
    pub fn hit_test_behavior(mut self, behavior: PlatformViewHitTestBehavior) -> Self {
        self.hit_test_behavior = behavior;
        self
    }

    /// Receives the actual element before it is attached to the document.
    #[must_use]
    #[cfg(target_arch = "wasm32")]
    pub fn on_element_created(mut self, callback: impl Fn(HtmlElement) + 'static) -> Self {
        self.on_element_created = Some(Rc::new(callback));
        self
    }

    /// Receives the stable ID once the browser acknowledges creation.
    #[must_use]
    pub fn on_platform_view_created(mut self, callback: impl Fn(PlatformViewId) + 'static) -> Self {
        self.on_platform_view_created = Some(Rc::new(callback));
        self
    }
}

#[cfg(target_arch = "wasm32")]
impl From<HtmlElementView> for Widget {
    fn from(view: HtmlElementView) -> Self {
        let behavior = view.hit_test_behavior;
        let transparent = behavior == PlatformViewHitTestBehavior::Transparent;
        let mut params = vec![0, u8::from(view.visible), u8::from(transparent)];
        let view_type = match &view.source {
            HtmlViewSource::Tag(tag) => {
                params.extend_from_slice(tag.as_bytes());
                format!("{HTML_TAG_VIEW_TYPE}:{}:{behavior:?}:{tag}", view.visible)
            }
            HtmlViewSource::Registered(view_type) => {
                if let Some(creation_params) = &view.creation_params {
                    params.extend_from_slice(creation_params.to_string().as_bytes());
                }
                format!(
                    "{HTML_FACTORY_VIEW_TYPE}{}:{behavior:?}:{view_type}",
                    view.visible
                )
            }
        };
        PlatformViewLink::new(
            view_type,
            move |reservation| {
                let controller = reservation.create_controller(params.clone(), TextDirection::Ltr);
                // Browser allocation is independent of placement. This
                // includes initially zero-size and nonvisual elements.
                let _ = controller.create_without_layout();
                let on_element = view.on_element_created.clone();
                let on_id = view.on_platform_view_created.clone();
                if on_element.is_some() || on_id.is_some() {
                    controller.add_on_platform_view_created_listener(move |id| {
                        if let Some(callback) = &on_element
                            && let Some(element) = created_element(id)
                        {
                            callback(element);
                        }
                        if let Some(callback) = &on_id {
                            callback(id);
                        }
                    });
                }
                controller
            },
            move |context, controller| {
                if let Some(direction) = Directionality::maybe_of(context) {
                    controller.set_layout_direction(direction);
                }
                PlatformViewSurface::new(controller)
                    .hit_test_behavior(behavior)
                    .into()
            },
        )
        .into()
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, thiserror::Error)]
#[error("HtmlElementView is only available on the web")]
struct UnsupportedHtmlElementView;

#[cfg(not(target_arch = "wasm32"))]
impl From<HtmlElementView> for Widget {
    fn from(view: HtmlElementView) -> Self {
        use incular_core::{ErrorDescription, FlutterError, FlutterErrorDetails};
        use incular_widgets::{Builder, ErrorWidget};

        let context = match view.source {
            HtmlViewSource::Tag(tag) => format!("while building HtmlElementView for tag {tag:?}"),
            HtmlViewSource::Registered(view_type) => {
                format!("while building HtmlElementView for view type {view_type:?}")
            }
        };
        Builder::new(move |_| {
            let error = UnsupportedHtmlElementView;
            let details = FlutterErrorDetails::from_error(&error)
                .library("widgets library")
                .context(ErrorDescription::new(context.clone()));
            FlutterError::report_error(&details);
            ErrorWidget::with_message(error.to_string()).into()
        })
        .into()
    }
}
