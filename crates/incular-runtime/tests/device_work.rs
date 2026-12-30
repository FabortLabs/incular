//! Background work of the device APIs runs in the application's Tokio runtime.

use incular_core::time::Duration;
use incular_platform::device::{DeviceError, DeviceFuture, spawn, spawn_blocking};
use incular_runtime::{Application, LastWindowPolicy, RuntimeWake};
use incular_widgets::SizedBox;
use std::sync::{Arc, mpsc};

struct Wake(mpsc::Sender<()>);

impl RuntimeWake for Wake {
    fn wake(&self) {
        let _ = self.0.send(());
    }
}

fn wait<T: Send + 'static>(answer: DeviceFuture<T>) -> Result<T, DeviceError> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(10), answer)
            .await
            .expect("the work answers")
    })
}

#[test]
fn device_work_runs_beside_the_ui_thread() {
    let mut application =
        Application::new(|_| SizedBox::shrink().into()).expect("a valid application");
    let (sender, wakes) = mpsc::channel();
    application.set_wake_handler(Arc::new(Wake(sender)));
    // From before the shell is ready, and from another thread.
    let early = std::thread::spawn(|| {
        spawn(async {
            tokio::time::sleep(Duration::from_millis(1)).await;
            Ok(std::thread::current().id())
        })
    })
    .join()
    .unwrap();
    application.install_background_work();
    wakes
        .recv_timeout(Duration::from_secs(10))
        .expect("the first work wakes the UI thread");
    application.process_runtime_work();
    let ui = std::thread::current().id();
    assert_ne!(wait(early).unwrap(), ui);

    // Later work needs no turn of the UI thread.
    assert_ne!(
        wait(spawn_blocking(|| Ok(std::thread::current().id()))).unwrap(),
        ui
    );
    assert_eq!(
        wait(spawn(async { Err::<(), _>(DeviceError::Busy) })),
        Err(DeviceError::Busy)
    );

    drop(application);
    assert_eq!(wait(spawn(async { Ok(()) })), Err(DeviceError::Stopped));
}

#[test]
fn device_work_starts_without_an_open_window() {
    let mut application =
        Application::new(|_| SizedBox::shrink().into()).expect("a valid application");
    application.set_last_window_policy(LastWindowPolicy::KeepRunning);
    application.install_background_work();
    assert!(application.close_window(application.primary_window()));

    let first = spawn(async { Ok(7) });
    application.process_runtime_work();
    assert_eq!(wait(first), Ok(7));
}
