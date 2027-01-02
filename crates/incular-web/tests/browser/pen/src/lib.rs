use incular_core::{Color, Size};
use incular_runtime::{Application, Runtime};
use incular_widgets::{Listener, Widget};
use serde_json::json;
use wasm_bindgen::prelude::*;
fn row(e: incular_widgets::RawPointerEvent) {
    let v = json!({
        "kind":format!("{:?}",e.kind),"phase":format!("{:?}",e.phase),
        "pointer":e.pointer,"device":e.device,"buttons":e.buttons,"button":e.button,
        "x":e.position.x,"y":e.position.y,"pressure":e.sample.pressure.map(|p|p.get()),
        "raw":e.sample.contact.raw_pressure,"min":e.sample.contact.pressure_min,
        "max":e.sample.contact.pressure_max,"tilt":e.sample.contact.tilt,
        "barrel":e.sample.stylus.map(|s|s.barrel_button),
        "altitude":e.sample.stylus.and_then(|s|s.orientation.map(|o|o.altitude)),
        "azimuth":e.sample.stylus.and_then(|s|s.orientation.map(|o|o.azimuth))
    });
    let trace = web_sys::window()
        .unwrap()
        .document()
        .unwrap()
        .get_element_by_id("trace")
        .unwrap();
    trace.set_text_content(Some(&format!(
        "{}{}\n",
        trace.text_content().unwrap_or_default(),
        v
    )));
}
#[wasm_bindgen(start)]
pub fn start() {
    let listener = Listener::new(Widget::box_(
        Size::new(600., 450.),
        Color::rgba(30, 150, 74, 255),
    ))
    .on_pointer_down(row)
    .on_pointer_move(row)
    .on_pointer_up(row)
    .on_pointer_hover(row)
    .on_pointer_cancel(row);
    let runtime = Runtime::new(listener.into()).unwrap();
    let app = Application::from_runtime(runtime, |_| {});
    incular_web::run_application_in(app, incular_web::CanvasTarget::Element("app".into())).unwrap();
}
