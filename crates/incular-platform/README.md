# incular-platform

## Architecture and support

| Contract | Status |
| --- | --- |
| Ownership | Portable native IDs, events, capabilities, commands, metrics and errors. |
| API class | backend; re-exports and path overrides follow the [architecture contract](https://github.com/FabortLabs/incular/blob/master/system-design/ARCHITECTURE.md). |
| Support | Portable contracts; Winit conversion and raw access belong to desktop. |

Owns portable native events and the logical/physical DPI boundary. Winit
translation and raw-handle extraction live in `incular_desktop::winit_adapter`.
Desktop adapters convert physical pointers through
`WindowMetrics` before hit testing.

`PlatformEvent::InputAt` carries an input event and its original time on the
framework's monotonic clock. Hosts can use it to preserve gesture timing
when delivering buffered native samples.

Hosts that receive Flutter-style predictive back messages can decode
`flutter/backgesture` with `StandardMethodCodec`, then use
`BackGestureEvent::try_from_method_call` before sending the event to the
framework. Message coordinates are already logical. Typed Android callers
can keep using `PredictiveBackEvent::from_android` for DPI conversion.

## Permissions and device requests

`device` holds what the device APIs share. Each API keeps a `DeviceHost` in a
`static`: it takes the app's requests to the handler that the shell installed,
holds those from before that, and lets a test answer instead (`fake`). One
answer is a `DeviceFuture`, sent through a `DeviceReply`. Many are
`DeviceEvents`, a bounded stream that drops the oldest event when the app falls
behind and runs the host's `on_stop` when the app drops it. `DeviceEventHub`
sends the same events to several listeners.

Shells install where work runs: `install_ui_thread` for `on_ui_thread`, and
`Application::install_background_work` for `spawn` and `spawn_blocking`. This
crate has no executor of its own. Desktop shells also install what
`request_quit` does (`install_quit`), and call `run_at_quit` on their way out for
what `at_quit` got.

`permissions` is the first such API: `permissions::install_host` is for shells
and `permissions::fake` for tests.

`clipboard` is the clipboard for app code. Native shells give
`install_blocking_host` a `Clipboard` that a background thread opens for the
requests that wait, in their order, and a function that starts to report
changes. `fake_memory` is a clipboard for tests. Text fields use the window's
synchronous `Clipboard` instead.

`links` opens addresses and reports the ones that open the app. Shells install
what opens them (`links::install_host`). Incoming ones arrive through
`Application::handle_application_activation`, which passes them to
`links::deliver` and to the outermost mounted router; a host never does so
itself. `DeclaredLinks` finds the link in a command line on Windows and Linux.

`screen` keeps the screen on while an app holds a `KeepOn`. It counts them, so a
host only turns its one setting on and off. `haptics` plays one effect.

`share` opens the share sheet. It checks what the app passes, and
`Content::paths_in` gives a native host files that other apps can read.

`network` tells how the device is connected. Shells install what starts to watch the
system (`network::install_host`) and call `network::report` for each change, also
for the same status; the module waits until it settles.

`icon_shortcuts`, `badge` and `store_review` are about the app's icon and its
store. Shortcuts open links, so a host hands them over like any other. A shell
without one of the three calls its `install_unsupported`.

`notifications` shows notifications through a `NotificationHost`. It checks what
the app passes, asks for the permission and makes one call after the other, so a
host only shows and cancels. A host keeps `Notification::response` with each
notification and hands it to `notifications::deliver` for a tap; the shell's
`install_opener` then brings the app to the front and follows the link.

`background` keeps the schedules of an app's tasks and runs them, in one place
for every system. A `BackgroundHost` only stores a record for each task, says
whether there is a network and a charger, and has the system start the app when
a task is due. With `Clock::App` the scheduler starts tasks itself while the app
runs; with `Clock::System` the host calls `run_task` or `run_due`. `finish`
gives the host a `Work` to keep the app going for and to show.

## Files

`files` has the pickers and the app's own folders. A `FileHandle` is a path, an
opener for a `std::fs::File`, a reader of slices (browsers) or bytes in memory;
a `FolderHandle` is a handler of `FolderRequest`s, so each shell brings only
what differs. `files::answer_storage` and `FolderHandle::from_path` serve
folders on the disk: a write goes to a file named `.incular-*` beside the target
and then takes its place. A `Turn` keeps the calls for one file in order.
`FolderHandle::in_memory` answers at once, for tests.

`FileDialogService` in the runtime stays for desktop apps that need a title, a
first folder or a certain window; the desktop shell opens its dialogs through it.

## Browser authorization

`web_auth::open(url, redirect)` starts one system browser authorization and
returns a validated callback or `Cancelled`. Exact redirect and OAuth state
matching, one-shot bounded loopback HTTP on Windows/Linux, native Apple
authentication sessions, Android Custom Tabs and same-origin browser popups;
no embedded web view or token exchange. Dropping the future cancels. Android
can deliver a cold-start callback once through `take_resumed(redirect, state)`.
See [browser sign-in](../../docs/content/docs/api/platform/web-auth.mdx) for the
worked OAuth2/PKCE example, restart handling and platform limitations.

## Window contract

`WindowId` is an Incular-owned `(slot, generation)` identity, never a Winit
ID or a native pointer. A window registry advances the generation whenever it
reuses a slot, allowing queued stale commands and handles to be rejected.

`WindowOptions` contains the portable desktop creation subset: title, initial
and minimum/maximum logical sizes, resizability, initial visibility,
decorations, transparency request, maximized state, borderless fullscreen,
portable window level, and optional validated RGBA window icon. `validate`
rejects contradictory or non-positive dimensions before native creation.

Mutable native policy is expressed with semantic `WindowOperation` values:
compositor-owned move/resize dragging, minimize/maximize/fullscreen,
resizability/decorations, logical size limits, window level/icon, and user
attention. `WindowRequestedState` is deliberately separate from
`WindowObservedState`: enqueueing a setter records application intent, while a
backend `StateChanged` event records only values the operating system can
actually report. An unobservable state is `None`, never guessed from intent.

`WindowCommand` pairs that ID with a data-only `WindowOperation`. Ordinary
fire-and-observe operations carry no request identity; operations whose native
outcome matters may carry a runtime-owned `NativeRequestId`. The platform
adapter reports those results as `NativeOperationCompletion`, using the stable
`PlatformOperationErrorKind` taxonomy rather than leaking Winit/native error
objects through the framework. A native close gesture is first represented by
`WindowEvent::platform(id, PlatformEvent::CloseRequested)` so the runtime can
apply an application close policy before issuing `Close`.

`PlatformCapabilities` is the runtime capability contract. It is grouped into
window control, display/placement, transient surfaces, native menus, data
transfer, application services, and advanced input instead of one platform
flag. `Unknown` means no backend/session has published support yet;
`Unsupported` is an explicit backend statement. This distinction is important
for session-dependent facilities such as Wayland placement and native desktop
services.

Transient capability discovery is role-aware. `native_surface` is the aggregate
summary, while popover, menu, context-menu, combo-box, and tooltip support can
be queried independently. A backend must report `Unsupported` rather than
silently manufacturing a top-level window that cannot honor the platform's
popup relationship. In particular, the current Wayland adapter does not claim
native popup support until the backend can provide real xdg-popup semantics.

## Displays and placement

`DisplayId` is a generational Incular identity, not a monitor name or an
enumeration index. `DisplaySnapshot` is immutable and distinguishes monitor
pixel size from optional desktop-global bounds and optional usable/work area.
Display-local logical/physical coordinates have dedicated wrapper types so a
mixed-DPI conversion never silently treats one monitor's scale as a global
desktop scale. Global screen positions likewise use explicit physical screen
types rather than widget `Offset` values.

Top-level placement is capability-gated. Win32, AppKit, and X11 can expose
Winit's physical desktop position/bounds; Wayland deliberately reports global
bounds, outer-position queries, and outer-position setters as unsupported.
Wayland still exposes display-local size/scale/name and current-display
association where Winit can provide them. A missing work area is represented as
`None` and must never be replaced with full monitor bounds under the same API.

`WindowEvent` associates existing `PlatformEvent` input/metrics/close data
with a normalized `WindowId`; `WindowLifecycle`, `RedrawRequested`, and
`StateChanged` provide the extra per-window state native adapters need without
extending the legacy single-window event stream. `AppLifecycleState` describes
the application as a whole, as in Flutter; desktop hosts derive it from their
windows with `AppLifecycleState::for_windows`. `AppLifecycleObservers` is the
handle that reads it, listens to it and asks before an exit.

Keyboard navigation, printable text and IME composition are normalized into
separate `InputEvent` variants. `TextInputConfiguration`, `TextInputState`, and
`TextInputCommand` form the data-only native text-input bridge: the runtime
selects the focused client, publishes selection/composing/caret state, and
receives explicit soft-keyboard actions through `PlatformEvent`. Winit adapters
apply those commands to the native IME; mobile hosts can consume the same
commands without a window dependency. `Clipboard` is the backend boundary;
the shared desktop runner installs an `arboard` system-clipboard bridge with a
safe in-memory fallback and publishes whether native clipboard interop is
actually available for the current session.

Pointer input has one metadata-rich representation. Mouse events carry a stable
process-local device ID, the complete pressed-button chord, and the button that
changed on Down/Up; primary, secondary, middle, back, forward, and representable
extra buttons use distinct portable bits. Touch uses the same event shape with
stable contact/device identity. `PointerPhase::Enter`/`Exit` represent native
surface crossings without fabricating a local coordinate on enter.

Native cursor policy is separate from cursor styling. `CursorGrabMode` and
validated `LogicalWindowPosition` back result-bearing window operations for
grab/lock, visibility, and cursor warping. `AdvancedInputCapabilities` reports
icons, visibility, position, confinement, and locking independently. Optional
Wayland pointer-constraints support remains `Unknown` until the actual Winit
operation reports success or a typed unsupported/native failure.

The scroll convention is positive logical `delta.y` increasing the controller
offset (content moves upward). Winit `LineDelta` is scaled by 40 logical px;
`PixelDelta` is converted through DPI and normalized to natural content
direction without rounding, preserving fractional trackpad movement. Key commands are delivered on pressed events
(including native repeats); control-text payloads such as Backspace are not
forwarded as committed text.

`SystemUiOverlayStyle::copy_with` replaces only supplied fields. Its
`Display` and `diagnostic_properties` expose Flutter's property names and
normalized sRGB values without changing the native host policy.

## Window animation cadence

`WindowOptions::frame_rate` defaults to `FrameRatePreference::Automatic`
(the existing platform cadence). `FrameRate::new(hz)` validates whole
frequencies from 1 through 1000. `AtMost(rate)` paces ongoing scheduled
animation work; it does not delay urgent input, layout, resize, capture or
GPU recovery. Idle/hidden windows never request periodic frames.
`Exactly(rate)` also caps scheduled work and requests a native display
cadence, not a guarantee of the hardware's refresh rate. It requires Android 11+ or iOS 15+; other hosts
report `Unsupported`, and a startup request falls back to Automatic with
a window platform diagnostic. `WindowHandle::set_frame_rate` completes
with the host's typed result and does not change the preference on rejection.
`capabilities().window.exact_frame_rate` describes API availability. Native
rate hints are withdrawn when the mobile surface is hidden, detached, or
no longer animating or touched.
