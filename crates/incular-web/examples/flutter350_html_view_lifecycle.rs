//! Browser fixture driven through the shared platform-view host interface.
#[cfg(target_arch = "wasm32")]
mod browser {
    use std::cell::Cell;

    use incular_runtime::{Application, Signal};
    use incular_widgets::{Center, PlatformViewLink, PlatformViewSurface, SizedBox, TextDirection};
    use wasm_bindgen::prelude::*;

    thread_local! {
        static MODE: Signal<u8> = Signal::new(0);
        static CREATED: Cell<u32> = const { Cell::new(0) };
    }

    #[wasm_bindgen]
    pub fn start_html_view_fixture() {
        let link = PlatformViewLink::new(
            "incular.html.tag",
            |params| {
                let view = params.create_controller(b"div".to_vec(), TextDirection::Ltr);
                view.add_on_platform_view_created_listener(|_| {
                    CREATED.with(|count| count.set(count.get() + 1));
                });
                view
            },
            |_, view| PlatformViewSurface::new(view).into(),
        );
        let app = Application::new(move |_| {
            let view = match MODE.with(Signal::get) {
                0 => SizedBox::new().width(200.).height(100.).child(link.clone()),
                1 => SizedBox::new().width(100.).height(50.).child(link.clone()),
                _ => SizedBox::new().width(100.).height(50.),
            };
            Center::new(view).into()
        })
        .unwrap();
        incular_web::run_application(app).unwrap();
    }

    #[wasm_bindgen]
    pub fn resize_html_view() {
        MODE.with(|mode| mode.set(1));
    }

    #[wasm_bindgen]
    pub fn remove_html_view() {
        MODE.with(|mode| mode.set(2));
    }

    #[wasm_bindgen]
    pub fn creation_callbacks() -> u32 {
        CREATED.with(Cell::get)
    }
}

fn main() {}
