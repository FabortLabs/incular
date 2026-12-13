//! Real WebGPU fixture for the browser's projected switch state.
#[cfg(target_arch = "wasm32")]
mod browser {
    use incular_accessibility::Role;
    use incular_core::Color;
    use incular_runtime::{Application, Signal};
    use incular_widgets::{ColoredBox, Column, Semantics, SizedBox};
    use wasm_bindgen::prelude::*;

    thread_local! {
        static VALUE: Signal<u8> = Signal::new(0);
    }

    #[wasm_bindgen]
    pub fn start_switch_fixture() {
        let app = Application::new(|_| {
            let value = VALUE.with(Signal::get);
            let switch = Semantics::new(SizedBox::square(40.))
                .role(Role::Switch)
                .label("Test switch");
            let switch = match value {
                0 => switch.toggled(false),
                1 => switch.toggled(true),
                _ => switch,
            };
            let checkbox = Semantics::new(SizedBox::square(40.))
                .role(Role::Checkbox)
                .label("Checked control")
                .checked(true)
                .toggled(false);
            let command = Semantics::new(SizedBox::square(40.))
                .role(Role::Button)
                .label("Command control")
                .toggled(true);
            ColoredBox::new(
                Color::rgba(18, 52, 86, 255),
                Column::new([switch, checkbox, command]),
            )
            .into()
        })
        .unwrap();
        incular_web::run_application(app).unwrap();
    }

    #[wasm_bindgen]
    pub fn set_switch_value(value: u8) {
        VALUE.with(|current| current.set(value));
    }
}

fn main() {}
