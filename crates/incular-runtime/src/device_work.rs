//! Runs the background work of the device APIs.

use crate::Application;
use incular_platform::device::{BackgroundWork, install_background};

#[cfg(not(target_arch = "wasm32"))]
impl Application {
    /// Lets [`incular_platform::device::spawn`] use this application's Tokio
    /// runtime, which the first work starts. Shells call it once the
    /// application has a wake handler.
    pub fn install_background_work(&self) {
        use crate::TokioHandle;
        use std::sync::{Arc, OnceLock};

        fn run(tokio: &TokioHandle, work: BackgroundWork) {
            match work {
                BackgroundWork::Future(future) => drop(tokio.spawn(future)),
                BackgroundWork::Blocking(work) => drop(tokio.spawn_blocking(work)),
                BackgroundWork::Sleep(duration, reply) => drop(tokio.spawn(async move {
                    crate::sleep(duration).await;
                    reply.send(Ok(()));
                })),
            }
        }

        let dispatcher = self.dispatcher();
        let started = Arc::new(OnceLock::new());
        install_background(move |work| {
            if let Some(tokio) = started.get() {
                return run(tokio, work);
            }
            // Only the UI thread can start it.
            let started = started.clone();
            dispatcher.dispatch(move |runtime| {
                run(started.get_or_init(|| runtime.tokio_handle()), work);
            });
        });
    }
}

#[cfg(target_arch = "wasm32")]
impl Application {
    /// Lets [`incular_platform::device::spawn`] run its work as tasks of the
    /// page.
    pub fn install_background_work(&self) {
        install_background(|work| {
            wasm_bindgen_futures::spawn_local(async move {
                match work {
                    BackgroundWork::Future(future) => future.await,
                    BackgroundWork::Blocking(work) => work(),
                    BackgroundWork::Sleep(duration, reply) => {
                        crate::sleep(duration).await;
                        reply.send(Ok(()));
                    }
                }
            });
        });
    }
}
