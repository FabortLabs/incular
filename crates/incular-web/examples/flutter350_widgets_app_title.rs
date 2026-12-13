//! Browser fixture for the Flutter 3.50 WidgetsApp title policy.
//! Build for wasm32 and load its wasm-bindgen output in a browser.
#[cfg(target_arch = "wasm32")]
mod browser {
    use std::rc::Rc;

    use incular_runtime::Runtime;
    use incular_widgets::{SizedBox, WidgetsApp, WindowChromeSink};
    use wasm_bindgen::prelude::*;

    struct DocumentTitle(web_sys::Document);

    impl WindowChromeSink for DocumentTitle {
        fn set_title(&self, title: &str) -> bool {
            self.0.set_title(title);
            true
        }
    }

    fn mount(app: WidgetsApp) -> Runtime {
        let mut runtime = Runtime::new(app.into_widget()).unwrap();
        let _ = runtime.run_frame(Default::default()).unwrap();
        runtime
    }

    #[wasm_bindgen]
    pub fn run_title_checks() {
        console_error_panic_hook::set_once();
        let document = web_sys::window().unwrap().document().unwrap();
        let sink = Rc::new(DocumentTitle(document.clone()));

        let app = || {
            WidgetsApp::empty()
                .builder(|_| SizedBox::shrink().into())
                .title_sink(sink.clone())
        };

        document.set_title("Host-owned title");
        assert!(app().bootstrap_spec().options.title.is_empty());
        assert!(mount(app()).evaluate_application_title().is_some());
        assert_eq!(document.title(), "Host-owned title");

        for (titled, label) in [
            (app().title(""), ""),
            (app().title("Explicit"), "Explicit"),
            (
                app().on_generate_title(|locale| format!("Generated {locale}")),
                "Generated en-US",
            ),
        ] {
            assert!(mount(titled).evaluate_application_title().is_none());
            assert_eq!(document.title(), label);
        }
    }
}

fn main() {}
