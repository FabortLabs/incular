//! Flutter-compatible application exit approval without native process shutdown.

use std::{
    future::Future,
    pin::Pin,
    sync::Arc,
    task::{Context, Poll, Wake, Waker},
};

use incular_core::{ErrorDescription, FlutterError, FlutterErrorDetails};
use incular_platform::{
    AppExitObserverFailure, AppExitObservers, AppExitResponse, FlutterAppExit, PlatformLifecycle,
    WindowId, message_codecs::JsonMethodCodecError,
};

use crate::{Application, RuntimeWake};

/// An exit that waits for the exit observers to decide.
pub(crate) struct PendingExit {
    /// The last window, which exits by closing. `None` exits regardless of
    /// windows.
    window: Option<WindowId>,
    decision: Pin<Box<dyn Future<Output = AppExitResponse>>>,
}

/// Wakes the event loop, which polls the decision again.
struct HostWaker(Arc<dyn RuntimeWake>);

impl Wake for HostWaker {
    fn wake(self: Arc<Self>) {
        self.0.wake();
    }
}

impl Application {
    /// The application's ordered exit observers. The handle can be used
    /// to dispose a subscription while an asynchronous request is pending.
    #[must_use]
    pub fn flutter_app_exit_observers(&self) -> AppExitObservers {
        self.app_lifecycle.exit_observers()
    }

    /// Answers an embedder's Flutter exit query; the host still decides
    /// whether to close any windows or stop the native process.
    pub async fn handle_flutter_app_exit_message(
        &self,
        channel: &str,
        payload: &[u8],
    ) -> Result<Option<Vec<u8>>, JsonMethodCodecError> {
        FlutterAppExit::route_message(channel, payload, || {
            ask_to_exit(self.flutter_app_exit_observers())
        })
        .await
    }

    /// Asks the exit observers about closing the last window. Returns whether
    /// they agreed at once; if they need time, the window closes when they do.
    pub(crate) fn may_exit(&mut self, window: WindowId) -> bool {
        self.ask_about_exit(Some(window));
        self.poll_pending_exit() == Some((Some(window), AppExitResponse::Exit))
    }

    /// Exits as when the user quits: asks the exit observers and, once they
    /// agree, stops the application whatever windows it has.
    pub fn request_exit(&mut self) {
        self.ask_about_exit(None);
        self.settle_pending_exit();
    }

    /// Asks once, however often the user tries to leave in the meantime.
    fn ask_about_exit(&mut self, window: Option<WindowId>) {
        let asking = self.pending_exit.as_ref().is_some_and(|pending| {
            pending
                .window
                .is_none_or(|window| self.contains_window(window))
        });
        if !asking {
            self.pending_exit = Some(PendingExit {
                window,
                decision: Box::pin(ask_to_exit(self.flutter_app_exit_observers())),
            });
        }
    }

    pub(crate) fn settle_pending_exit(&mut self) {
        match self.poll_pending_exit() {
            Some((Some(window), AppExitResponse::Exit)) => {
                self.close_window(window);
            }
            Some((None, AppExitResponse::Exit)) => {
                self.handle_application_lifecycle(PlatformLifecycle::Stopping);
                self.should_exit = true;
            }
            Some((_, AppExitResponse::Cancel)) | None => {}
        }
    }

    fn poll_pending_exit(&mut self) -> Option<(Option<WindowId>, AppExitResponse)> {
        let mut pending = self.pending_exit.take()?;
        let waker = self.wake.clone().map_or_else(
            || Waker::noop().clone(),
            |wake| Arc::new(HostWaker(wake)).into(),
        );
        match pending
            .decision
            .as_mut()
            .poll(&mut Context::from_waker(&waker))
        {
            Poll::Ready(response) => Some((pending.window, response)),
            Poll::Pending => {
                self.pending_exit = Some(pending);
                None
            }
        }
    }
}

async fn ask_to_exit(observers: AppExitObservers) -> AppExitResponse {
    observers.request_exit(report_failure).await
}

fn report_failure(failure: AppExitObserverFailure) {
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
}
