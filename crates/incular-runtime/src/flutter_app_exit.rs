//! Flutter-compatible application exit approval without native process shutdown.

use incular_core::{ErrorDescription, FlutterError, FlutterErrorDetails};
use incular_platform::{AppExitObservers, FlutterAppExit, message_codecs::JsonMethodCodecError};

use crate::Application;

impl Application {
    /// The application's ordered exit observers. The handle can be used
    /// to dispose a subscription while an asynchronous request is pending.
    #[must_use]
    pub fn flutter_app_exit_observers(&self) -> AppExitObservers {
        self.flutter_app_exit_observers.clone()
    }

    /// Answers an embedder's Flutter exit query; the host still decides
    /// whether to close any windows or stop the native process.
    pub async fn handle_flutter_app_exit_message(
        &self,
        channel: &str,
        payload: &[u8],
    ) -> Result<Option<Vec<u8>>, JsonMethodCodecError> {
        FlutterAppExit::route_message(channel, payload, || {
            self.flutter_app_exit_observers.request_exit(|failure| {
                let message = failure
                    .payload
                    .downcast_ref::<&str>()
                    .copied()
                    .or_else(|| failure.payload.downcast_ref::<String>().map(String::as_str))
                    .unwrap_or("application exit observer panicked");
                FlutterError::report_error(
                    &FlutterErrorDetails::new(message)
                        .library("widgets library")
                        .context(ErrorDescription::new(
                            "while dispatching notifications for WidgetsBindingObserver.didRequestAppExit",
                        )),
                );
            })
        })
        .await
    }
}
