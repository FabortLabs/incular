# incular-windows

## Architecture and support

| Contract | Status |
| --- | --- |
| Ownership | Windows desktop entry and native services over the shared desktop host. |
| API class | backend; re-exports and path overrides follow the [architecture contract](https://github.com/FabortLabs/incular/blob/master/system-design/ARCHITECTURE.md). |
| Support | Desktop adapter; Stage A native lifecycle validated on Windows. |

Windows facade over the shared Incular desktop shell. In addition to the crash
reporter, this crate supplies the Win32 display work-area service used by
placement APIs. `GetMonitorInfoW`/`MONITORINFO.rcWork` is queried from Winit's
live `HMONITOR`, so centering respects the taskbar and other reserved desktop
space without teaching the shared desktop crate about Win32 handles.

Windows adapter for Incular's shared desktop shell. `incular-desktop` owns the
common Winit/WGPU/AccessKit runner; this crate owns Windows-specific lifecycle
hooks and native services.

Display, preference and input-device changes arrive through a hidden top-level
window. Windows sends those broadcasts to window procedures directly, so a
message hook on the event loop never sees them. The shared shell reads the
displays again when one arrives, and otherwise every two seconds while its
loop is turning.

Retained transient surfaces are created as owned Win32 top-level windows. They
are initially hidden, then shown with `SW_SHOWNOACTIVATE`; the native adapter
applies and verifies `WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW` after Winit's first
visibility transition so custom menus/tooltips stay out of task switching and
cannot steal foreground activation. The shared desktop shell continues to own
their WGPU surface and retained input routing.

Winit destroys Win32 windows asynchronously: `Window::drop` posts its private
destroy message and `WindowEvent::Destroyed` follows the resulting
`DestroyWindow`. The Windows service advertises that lifecycle contract so the
shared shell tracks every dropped parent/transient native ID and delays final
event-loop exit until all destruction acknowledgements arrive. This guarantees
an owned transient cannot be stranded after its Incular owner closes.

The desktop runner installs a process crash handler while an application is
active. If native or dependency code reaches Windows stack-overflow exception
`0xC00000FD` before Incular's frame guards can report it, the handler writes a
minidump to `%LOCALAPPDATA%\Incular\CrashReports` (or
`INCULAR_CRASH_REPORT_DIR`).

The `media` feature plays videos and sounds with `Windows.Media.Playback`. Frames
are copied on the GPU into textures that the renderer shares.

`incular::permissions` reads the privacy settings with `AppCapability` and opens
their pages. Notifications need no permission here.

`links::open` goes through the shell. When the app starts, it registers the schemes
it declares under `HKEY_CURRENT_USER\Software\Classes`, with its ID as
`IncularAppId`. It takes over a scheme that nobody has, that it wrote earlier, or
whose program is gone; another app keeps its own.

`incular::share` opens the share window for the active window.

`incular::network` follows `NetworkInformation`.

`incular::icon_shortcuts` are tasks of the jump list, each of which starts the app
with its link. `incular::badge` is a picture over the taskbar buttons of the open
windows. `incular::store_review` needs the app's package from the store.

`incular::notifications` shows toasts. An app without an installer has to say who
it is, so at its start it writes its name and a COM class under
`HKEY_CURRENT_USER\Software\Classes`. Windows calls that class for a click, and
starts the app for it.

`incular::background` runs tasks while the app is open. `GetSystemPowerStatus`
says whether the computer is on mains power.
