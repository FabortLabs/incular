//! Browser fixture for the Flutter 3.50 first-render readiness event.
#[cfg(target_arch = "wasm32")]
mod browser {
    use std::cell::RefCell;

    use incular_core::{Color, Size};
    use incular_runtime::{Application, FirstFrameController, Signal};
    use incular_widgets::Widget;
    use wasm_bindgen::prelude::*;

    thread_local! {
        static GATE: RefCell<Option<FirstFrameController>> = const { RefCell::new(None) };
        static PAINT: Signal<bool> = Signal::new(false);
    }

    #[wasm_bindgen]
    pub fn start_first_frame_fixture() {
        let mut first = true;
        let app = Application::new(move |ctx| {
            if std::mem::take(&mut first) {
                let gate = ctx.first_frame_controller();
                gate.defer_first_frame();
                GATE.set(Some(gate));
            }
            let color = if PAINT.with(Signal::get) {
                Color::rgba(0, 30, 220, 255)
            } else {
                Color::rgba(230, 0, 20, 255)
            };
            Widget::box_(Size::new(200., 200.), color)
        })
        .unwrap();
        incular_web::run_application(app).unwrap();
    }

    #[wasm_bindgen]
    pub fn release_first_frame() {
        GATE.with(|slot| slot.borrow_mut().take().unwrap().allow_first_frame());
    }

    #[wasm_bindgen]
    pub fn repaint_fixture() {
        PAINT.with(|signal| signal.set(true));
    }
}

fn main() {}
