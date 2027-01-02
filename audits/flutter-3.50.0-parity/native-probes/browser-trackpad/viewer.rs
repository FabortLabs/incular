use std::cell::RefCell;

use incular_config::EdgeInsets;
use incular_core::{Color, Size};
use incular_runtime::{Application, Runtime};
use incular_web::CanvasTarget;
use incular_widgets::{Center, InteractiveViewer, Listener, TransformationController, Widget};
use serde_json::json;
use wasm_bindgen::prelude::*;

thread_local! {
    static TRACE: RefCell<Vec<serde_json::Value>> = const { RefCell::new(Vec::new()) };
}

#[wasm_bindgen]
pub fn mount() -> Result<(), JsValue> {
    let controller = TransformationController::new();
    let viewer = InteractiveViewer::new(Widget::box_(
        Size::new(300., 300.),
        Color::rgba(30, 150, 74, 255),
    ))
    .boundary_margin(EdgeInsets::all(500.))
    .max_scale(10.)
    .min_scale(0.1)
    .scale_factor(100.)
    .transformation_controller(controller.clone());
    let listener = Listener::new(viewer).on_pointer_signal(move |event| {
        let matrix = controller.value();
        TRACE.with_borrow_mut(|trace| {
            trace.push(json!({
                "kind": format!("{:?}", event.kind),
                "dx": event.scroll_delta.x,
                "dy": event.scroll_delta.y,
                "scale": event.scale_signal,
                "x": event.position.x,
                "y": event.position.y,
                "tx": matrix.translation_offset().x,
                "ty": matrix.translation_offset().y,
                "zoom": matrix.to_kurbo().as_coeffs()[0],
            }));
        });
    });
    let runtime = Runtime::new(Center::new(listener).into())
        .map_err(|error| JsValue::from_str(&error.to_string()))?;
    incular_web::run_application_in(
        Application::from_runtime(runtime, |_| {}),
        CanvasTarget::Element("surface".into()),
    )
    .map_err(|error| JsValue::from_str(&error.to_string()))
}

#[wasm_bindgen]
pub fn trace() -> String {
    TRACE.with_borrow(|trace| serde_json::to_string(trace).unwrap_or_default())
}
