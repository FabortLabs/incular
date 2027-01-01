//! An error reporter owned by the application instead of the run wrapper.
use incular_core::FlutterError;
use incular_runtime::Application;
use incular_widgets::SizedBox;

fn main() {
    let mut app = Application::new(|_| SizedBox::shrink().into())
        .expect("valid root")
        .on_error(FlutterError::present_error);
    app.dispatcher().dispatch(|_| {
        FlutterError::report_error(&incular_core::FlutterErrorDetails::new(
            "example recoverable error",
        ));
    });
    app.process_runtime_work();
}
