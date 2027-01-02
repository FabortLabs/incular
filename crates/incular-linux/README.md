# incular-linux

## Architecture and support

| Contract | Status |
| --- | --- |
| Ownership | Linux desktop entry and native services over the shared desktop host. |
| API class | backend; re-exports and path overrides follow the [architecture contract](https://github.com/FabortLabs/incular/blob/master/system-design/ARCHITECTURE.md). |
| Support | Desktop adapter; Linux runtime behavior requires Linux validation. |

Linux facade over the shared Winit desktop shell. X11 exposes desktop-global
window positions and monitor bounds through the shared adapter. Wayland
deliberately exposes neither top-level global positions nor setters. A reliable
per-monitor X11 usable-area service is not currently installed, so `work_area`
is explicitly unsupported rather than approximated from full monitor bounds.

X11 `Auto` transients use override-redirect windows with the appropriate EWMH
popup/menu/combo/tooltip type hint. Wayland deliberately reports native
transient hosting unsupported with stable Winit 0.30: Incular will not emulate
`xdg_popup` with a coordinate-positioned top-level window, so the semantic
transient remains in the owning overlay until a real xdg-positioner path exists.

Reduced motion, contrast and the text size (GNOME's `text-scaling-factor`) come
from the settings portal, also while the application runs. On X11 the desktop
puts the text size into `Xft.dpi`, so there it scales the whole window instead.

Linux adapter for Incular's shared desktop shell.

`incular-desktop` owns the common Winit event loop, WGPU surface/renderer
lifecycle, AccessKit bridge, window-ID mapping, frame scheduling, clipboard,
and normalized keyboard/pointer/touch/IME routing. This crate exposes the Linux
runner facade and is the ownership boundary for future Linux-only services or
lifecycle behavior.

The adapter intentionally does not duplicate or source-include the shared
desktop implementation.

The `media` feature plays videos and sounds with GStreamer. It is loaded when the
first one opens: building needs no headers, and an application starts without it.

The software video producer uploads the newest decoded RGBA sample only
once per live GPU allocation, even when several widgets or a resizing
window draw it at different sizes. A new publication, flushing seek,
device change or matching-device release invalidates that upload; failures
remain retryable. This does not change GStreamer's format negotiation,
stride assumptions or hardware-decoder support.

`links::open` asks the desktop portal, and `xdg-open` where there is none.
`incular::network` asks NetworkManager, and the portal where the app cannot reach
it.

`incular::badge` sends the signal of Ubuntu's old launcher, which KDE and Ubuntu's
dock hear. It needs the app's id from `cargo incular`.

`incular::notifications` talks to `org.freedesktop.Notifications` on the session
bus. That service keeps none for later, and reports taps only while the app runs.

`incular::background` runs tasks while the app is open. `/sys/class/power_supply`
says whether the computer is on mains power.
