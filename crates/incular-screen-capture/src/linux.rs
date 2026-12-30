//! Linux: the ScreenCast portal, in which the user chooses, with the frames
//! coming through PipeWire. X servers let an app read the screen itself, which
//! is how it captures a display that the app names, and all there is on a
//! desktop without the portal.

#[path = "linux/memory.rs"]
mod memory;
#[path = "linux/pipewire.rs"]
mod pipewire;
#[path = "linux/pod.rs"]
mod pod;
#[path = "linux/portal.rs"]
mod portal;
#[path = "linux/x11.rs"]
mod x11;

use crate::{CaptureOptions, ScreenCapture, ScreenCaptureCapabilities, ScreenCaptureRequest};
use incular_platform::{
    CapabilitySupport::{self, Supported, Unknown, Unsupported},
    device::{DeviceError, DeviceReply, spawn, spawn_blocking},
};
use portal::Asked;

/// Which display server the app can ask.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Session {
    /// Only the portal shows the screen. An X server inside of it does not.
    Wayland,
    X11,
    None,
}

fn session() -> Session {
    let is_set = |name| std::env::var_os(name).is_some_and(|value| !value.is_empty());
    if is_set("WAYLAND_DISPLAY") {
        Session::Wayland
    } else if is_set("DISPLAY") {
        Session::X11
    } else {
        Session::None
    }
}

pub(crate) fn capabilities() -> ScreenCaptureCapabilities {
    let has_pipewire = CapabilitySupport::from_supported(pipewire::is_installed());
    let (start, system_dialog, choose_display) = match session() {
        Session::Wayland => (has_pipewire, has_pipewire, Unsupported),
        // Only a call to the portal tells whether the desktop has one.
        Session::X11 if has_pipewire.is_supported() => (Supported, Unknown, Supported),
        Session::X11 => (Supported, Unsupported, Supported),
        Session::None => (Unsupported, Unsupported, Unsupported),
    };
    ScreenCaptureCapabilities {
        start,
        other_apps: start,
        system_dialog,
        choose_display,
        hide_pointer: start,
    }
}

pub(crate) fn answer(request: ScreenCaptureRequest) {
    // The futures of `spawn` only say when the work ended.
    match (session(), request) {
        (Session::None, request) => request.fail(DeviceError::Unsupported),
        (Session::X11, ScreenCaptureRequest::Displays { reply }) => {
            drop(spawn_blocking(move || {
                reply.send(x11::displays());
                Ok(())
            }));
        }
        (Session::Wayland, request @ ScreenCaptureRequest::Displays { .. }) => {
            request.fail(DeviceError::Unsupported);
        }
        (session, ScreenCaptureRequest::Start { options, reply }) => {
            drop(spawn(async move {
                start(session, options, reply).await;
                Ok(())
            }));
        }
    }
}

async fn start(
    session: Session,
    options: CaptureOptions,
    reply: DeviceReply<Option<ScreenCapture>>,
) {
    if options.display.is_some() {
        match session {
            Session::X11 => x11::start(options, reply),
            Session::Wayland | Session::None => reply.send(Err(DeviceError::Unsupported)),
        }
        return;
    }
    let asked = if pipewire::is_installed() {
        portal::start(&options).await
    } else {
        Asked::NoPortal
    };
    match asked {
        Asked::Answered(answer) => reply.send(answer),
        Asked::NoPortal if session == Session::X11 => x11::start(options, reply),
        Asked::NoPortal => reply.send(Err(DeviceError::Unsupported)),
    }
}
