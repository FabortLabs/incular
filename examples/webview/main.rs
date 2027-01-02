//! A local document, without JavaScript, network requests or design systems.
use incular::{
    device,
    prelude::*,
    webview::{Event, Options, WebViewController},
};
use std::cell::OnceCell;

thread_local! {
    static VIEW: OnceCell<WebViewController> = const { OnceCell::new() };
}

fn main() {
    let app = Application::new(|_| {
        VIEW.with(|view| {
            if let Some(view) = view.get() {
                return view.widget();
            }
            let controller = match WebViewController::new(Options::default()) {
                Ok(controller) => controller,
                Err(error) => return Text::new(error.to_string()).into(),
            };
            let mut events = controller.events();
            let widget = controller.widget();
            let _ = view.set(controller);
            drop(device::spawn(async move {
                while let Some(event) = events.try_next().await? {
                    if matches!(event, Event::Ready(_)) {
                        device::post_to_ui_thread(|| {
                            VIEW.with(|view| {
                                if let Some(controller) = view.get() {
                                    let answer = controller.load_html(
                                        "<!doctype html><title>Local HTML</title><h1>Hello from Incular</h1><p>No script or remote request.</p>",
                                    );
                                    drop(device::spawn(answer));
                                }
                            });
                        });
                    }
                }
                Ok(())
            }));
            widget
        })
    }).expect("valid web view application");
    incular::run(app).expect("web view application");
}
