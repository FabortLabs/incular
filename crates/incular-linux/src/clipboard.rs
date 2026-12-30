//! Hears of clipboard changes on X11. Wayland tells only the focused window,
//! through the event loop's own connection.

use incular_platform::{clipboard::report_change, device::DeviceError};
use x11rb::{
    connection::Connection as _,
    protocol::{
        Event,
        xfixes::{ConnectionExt as _, SelectionEventMask},
        xproto::{ConnectionExt as _, CreateWindowAux, WindowClass},
    },
    rust_connection::RustConnection,
};

pub(super) fn install() {
    // `arboard` goes by the same variable.
    let is_x11 = std::env::var_os("WAYLAND_DISPLAY").is_none_or(|name| name.is_empty());
    let watch: fn() -> Result<(), DeviceError> = watch;
    incular_desktop::install_device_clipboard(is_x11.then_some(watch));
}

/// A connection of its own: Winit's would hand these events to the event loop,
/// which skips what it does not know.
fn watch() -> Result<(), DeviceError> {
    let (connection, clipboard) = connect().map_err(|error| DeviceError::Platform {
        code: 0,
        message: error.to_string(),
    })?;
    std::thread::Builder::new()
        .name("incular-clipboard".into())
        .spawn(move || {
            // Ends with the connection.
            while let Ok(event) = connection.wait_for_event() {
                if let Event::XfixesSelectionNotify(event) = event
                    && event.selection == clipboard
                {
                    report_change();
                }
            }
        })
        .map(drop)
        .map_err(|_| DeviceError::Unavailable)
}

/// Returns the connection and the clipboard's atom.
fn connect() -> Result<(RustConnection, u32), Box<dyn std::error::Error>> {
    let (connection, screen) = x11rb::connect(None)?;
    let root = &connection.setup().roots[screen];
    let window = connection.generate_id()?;
    // Never shown; the events need a window to go to.
    connection.create_window(
        0,
        window,
        root.root,
        0,
        0,
        1,
        1,
        0,
        WindowClass::INPUT_ONLY,
        0,
        &CreateWindowAux::new(),
    )?;
    let clipboard = connection.intern_atom(false, b"CLIPBOARD")?.reply()?.atom;
    // The server wants to know the version before anything else.
    connection.xfixes_query_version(5, 0)?.reply()?;
    connection
        .xfixes_select_selection_input(window, clipboard, SelectionEventMask::SET_SELECTION_OWNER)?
        .check()?;
    Ok((connection, clipboard))
}
