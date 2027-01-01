//! Keeps the screen on through the desktop's screen saver service, or through
//! the desktop portal where a sandbox hides that.

use ashpd::desktop::{
    Request,
    inhibit::{InhibitFlags, InhibitOptions, InhibitProxy},
};
use futures_util::lock::Mutex;
use incular_platform::{
    CapabilitySupport,
    device::{DeviceError, spawn},
    screen::{Capabilities, install_host},
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

const REASON: &str = "Keeps the screen on";

pub(super) fn install() {
    let screen = Arc::new(Screen::default());
    let released = screen.clone();
    install_host(
        Capabilities::new(CapabilitySupport::Supported),
        move |reply| {
            let screen = screen.clone();
            screen.wanted.store(true, Ordering::Release);
            drop(spawn(async move {
                reply.send(screen.update().await);
                Ok(())
            }));
        },
        move || {
            let screen = released.clone();
            screen.wanted.store(false, Ordering::Release);
            drop(spawn(async move { screen.update().await }));
        },
    );
}

/// The calls to the desktop take a moment, and the app may change its mind
/// meanwhile. So each change says what is wanted, and then brings the desktop
/// there when its turn comes.
#[derive(Default)]
struct Screen {
    wanted: AtomicBool,
    hold: Mutex<Option<Hold>>,
}

impl Screen {
    async fn update(&self) -> Result<(), DeviceError> {
        let mut hold = self.hold.lock().await;
        if !self.wanted.load(Ordering::Acquire) {
            if let Some(hold) = hold.take() {
                hold.release().await;
            }
        } else if hold.is_none() {
            *hold = Some(Hold::new().await.ok_or(DeviceError::Unavailable)?);
        }
        Ok(())
    }
}

/// Both also end when the app does, because its connection closes.
enum Hold {
    ScreenSaver {
        service: ScreenSaverProxy<'static>,
        cookie: u32,
    },
    Portal(Box<Request<()>>),
}

#[zbus::proxy(
    interface = "org.freedesktop.ScreenSaver",
    default_service = "org.freedesktop.ScreenSaver",
    default_path = "/org/freedesktop/ScreenSaver",
    gen_blocking = false
)]
trait ScreenSaver {
    fn inhibit(&self, application: &str, reason: &str) -> zbus::Result<u32>;
    fn un_inhibit(&self, cookie: u32) -> zbus::Result<()>;
}

impl Hold {
    /// `None` when the desktop has neither.
    async fn new() -> Option<Self> {
        if let Ok(hold) = Self::screen_saver().await {
            return Some(hold);
        }
        let options = InhibitOptions::default().set_reason(REASON);
        let request = InhibitProxy::new()
            .await
            .ok()?
            .inhibit(None, InhibitFlags::Idle.into(), options)
            .await
            .ok()?;
        Some(Self::Portal(Box::new(request)))
    }

    async fn screen_saver() -> zbus::Result<Self> {
        let service = ScreenSaverProxy::new(&zbus::Connection::session().await?).await?;
        let program = std::env::current_exe().unwrap_or_default();
        let name = program.file_stem().unwrap_or_default().to_string_lossy();
        let cookie = service.inhibit(&name, REASON).await?;
        Ok(Self::ScreenSaver { service, cookie })
    }

    async fn release(self) {
        // Fails when the desktop's service restarted, and then nothing is held.
        match self {
            Self::ScreenSaver { service, cookie } => drop(service.un_inhibit(cookie).await),
            Self::Portal(request) => drop(request.close().await),
        }
    }
}
