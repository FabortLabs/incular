//! Opens addresses through the desktop portal, or `xdg-open` where there is
//! none. Links reach the app as an argument, through its desktop entry.

use ashpd::{
    PortalError,
    desktop::{ResponseError, open_uri::OpenFileRequest},
};
use incular_platform::{
    CapabilitySupport,
    device::{DeviceError, DeviceReply, spawn, spawn_blocking},
    links::{Capabilities, Url, install_host},
};
use std::{
    process::{Command, Stdio},
    thread,
    time::Duration,
};

pub(super) fn install() {
    let supported = CapabilitySupport::Supported;
    install_host(Capabilities::new(supported, supported), |url, reply| {
        drop(spawn(async move {
            open(url, reply).await;
            Ok(())
        }));
    });
}

async fn open(url: Url, reply: DeviceReply<()>) {
    if let Some(answer) = ask_portal(&url).await {
        return reply.send(answer);
    }
    drop(spawn_blocking(move || {
        xdg_open(&url, reply);
        Ok(())
    }));
}

/// `None` when the desktop has no such portal.
async fn ask_portal(url: &Url) -> Option<Result<(), DeviceError>> {
    let uri = ashpd::Uri::parse(url.as_str()).ok()?;
    let request = OpenFileRequest::default().send_uri(&uri).await;
    match request.and_then(|request| request.response()) {
        Ok(())
        // The user closed the list of apps.
        | Err(
            ashpd::Error::Response(ResponseError::Cancelled)
            | ashpd::Error::Portal(PortalError::Cancelled(_)),
        ) => Some(Ok(())),
        Err(ashpd::Error::Response(ResponseError::Other)) => {
            Some(Err(DeviceError::Unavailable))
        }
        Err(_) => None,
    }
}

/// Some desktops have `xdg-open` turn into the browser, which then ends when
/// the user closes it. So this waits a moment for a failure and no longer.
fn xdg_open(url: &Url, reply: DeviceReply<()>) {
    const PATIENCE: Duration = Duration::from_secs(3);
    const STEP: Duration = Duration::from_millis(50);

    let program = Command::new("xdg-open")
        .arg(url.as_str())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let Ok(mut program) = program else {
        return reply.send(Err(DeviceError::Unavailable));
    };
    let mut waited = Duration::ZERO;
    while waited < PATIENCE {
        match program.try_wait() {
            Ok(None) => thread::sleep(STEP),
            Ok(Some(status)) if !status.success() => {
                return reply.send(Err(DeviceError::Unavailable));
            }
            Ok(Some(_)) | Err(_) => return reply.send(Ok(())),
        }
        waited += STEP;
    }
    reply.send(Ok(()));
    // The system keeps a program that ended until its parent asks for it. This
    // thread is not one of the runtime's, which the app waits for at its end.
    let _ = thread::Builder::new()
        .name("incular-xdg-open".to_owned())
        .spawn(move || program.wait());
}
