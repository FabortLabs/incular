//! Browser fixture for the unsupported local file constructor.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn open_local_image() {
    use wasm_bindgen::JsValue;
    std::panic::set_hook(Box::new(|panic| {
        let _ = js_sys::Reflect::set(
            &js_sys::global(),
            &JsValue::from_str("incularFileImagePanic"),
            &JsValue::from_str(&panic.to_string()),
        );
    }));
    let _ = incular_widgets::Image::file("/home/flutter/dash.png");
}

fn main() {}
