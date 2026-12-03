//! Browser fixture for the public tag-based HtmlElementView API.
#[cfg(target_arch = "wasm32")]
mod browser {
    use std::cell::Cell;

    use incular_core::Color;
    use incular_runtime::{Application, Signal};
    use incular_web::HtmlElementView;
    use incular_widgets::{
        Center, ColoredBox, GestureDetector, PlatformViewHitTestBehavior, SizedBox, Widget,
    };
    use wasm_bindgen::prelude::*;

    thread_local! {
        static MODE: Signal<u8> = Signal::new(0);
        static CREATED: Cell<u32> = const { Cell::new(0) };
        static CONNECTED_AT_CREATION: Cell<bool> = const { Cell::new(false) };
        static TAPS: Cell<u32> = const { Cell::new(0) };
    }

    fn view(tag: &str) -> HtmlElementView {
        HtmlElementView::from_tag_name(tag)
            .on_element_created(|element| {
                if element.is_connected() {
                    CONNECTED_AT_CREATION.set(true);
                }
                element
                    .set_attribute("data-fixture-created", &element.tag_name())
                    .unwrap();
            })
            .on_platform_view_created(|_| CREATED.with(|count| count.set(count.get() + 1)))
    }

    #[wasm_bindgen]
    pub fn start_html_view_fixture() {
        let app = Application::new(move |_| {
            let (node, width, height): (Option<Widget>, _, _) = match MODE.with(Signal::get) {
                0 => (Some(view("div").into()), 200., 100.),
                1 => (Some(view("div").into()), 100., 50.),
                3 => (Some(view("script").is_visible(false).into()), 200., 100.),
                4 => (
                    Some(
                        view("table")
                            .hit_test_behavior(PlatformViewHitTestBehavior::Transparent)
                            .into(),
                    ),
                    200.,
                    100.,
                ),
                _ => (None, 100., 50.),
            };
            let mut sized = SizedBox::new().width(width).height(height);
            if let Some(node) = node {
                sized = sized.child(node);
            }
            Center::new(
                GestureDetector::new(ColoredBox::new(Color::rgba(0, 255, 0, 255), sized))
                    .on_tap(|| TAPS.with(|count| count.set(count.get() + 1))),
            )
            .into()
        })
        .unwrap();
        incular_web::run_application(app).unwrap();
    }

    #[wasm_bindgen]
    pub fn set_html_view_mode(mode: u8) {
        MODE.with(|current| current.set(mode));
    }

    #[wasm_bindgen]
    pub fn creation_callbacks() -> u32 {
        CREATED.with(Cell::get)
    }

    #[wasm_bindgen]
    pub fn tap_count() -> u32 {
        TAPS.with(Cell::get)
    }

    #[wasm_bindgen]
    pub fn connected_at_creation() -> bool {
        CONNECTED_AT_CREATION.with(Cell::get)
    }
}

fn main() {}
