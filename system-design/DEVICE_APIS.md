# Device APIs

Status: **proposed** (2026-12-29). Permissions are being built to these rules;
nothing else here exists yet. When a piece lands, move what it settles into
the crate's README and the docs, and delete it from here.

This covers what an app asks of the device rather than of a window: clipboard,
notifications, screen capture, files, camera, Bluetooth, biometrics, codecs,
links and background work, on Android, iOS, Windows, Linux, macOS and the web.
[API_DESIGN.md](API_DESIGN.md) still applies. [MOBILE.md](MOBILE.md) §11 to §13
describe the native projects; where §12.3 shows a context-level permission
API, this page replaces it.

## 1. What exists today

"—" means there is nothing an app can call.

| Item | Windows, macOS, Linux | Android, iOS | Web |
| --- | --- | --- | --- |
| Clipboard | text, HTML, files, RGBA images | plain text | text, HTML, images through a page buffer that a paste refreshes |
| Notifications | show, update, close, actions; no schedule | — | — |
| Screen capture | — | — | — |
| Files | open, save and folder dialogs; app data directory | app data directory | — |
| Camera, Bluetooth, biometrics | — | — | — |
| Codecs | — (the media player hides its own) | — | — |
| Links in | `ApplicationActivation::OpenUrls`: macOS from the system, Windows and Linux from a second instance; no scheme is registered | — | the page's address, through `Router` |
| Links out | — | — | — |
| Background work | — | — | — |

Three habits in the current services make them awkward for this list: they hang
off `BuildContext` and return `Option`, so async code must capture them first;
each has its own error enum; and file dialogs return a `PathBuf`, which neither
a browser nor an Android `content:` address has.

## 2. The shape

```rust
use incular::{camera, device::DeviceError, reactive::Action};

let photo = Action::<(), Option<camera::Photo>, DeviceError>::new(|()| camera::take_photo());
// In a tap: photo.dispatch(()). In a build: match photo.state() { .. }
```

The same rules hold for every API, so knowing one is knowing all:

1. **One module per API, plain functions.** `incular::camera`,
   `incular::links`, and so on. No context, no `Option` service, no manager
   object. None of the names go into the prelude.
2. **The call starts the work.** Functions return
   `DeviceFuture<T>`, which resolves to `Result<T, DeviceError>` and is
   `Send + 'static` on every target. They are not `async fn`: browsers allow a
   picker or prompt only while they handle the user's gesture, which has passed
   by the time a task is first polled. `Action::dispatch` calls its closure
   inside the tap, so the example works; `|()| async move { .. }` would not.
3. **Any thread.** The backend moves to the UI thread itself.
4. **Things that keep running are handles.** `camera::open` gives a `Camera`,
   `bluetooth::scan` a `DeviceEvents<T>`, which is a bounded `Stream`.
   Dropping the handle stops the hardware. There is no `start` and `stop` pair
   to forget.
5. **Slow readers never grow memory.** Frames keep only the newest. Events that
   must not vanish, such as Bluetooth notifications, sit in a fixed queue, and
   the stream reports how many were lost.
6. **Cancelling is not failing.** A closed picker is `Ok(None)`. The exception
   is a check that guards something: closing it is an error, so that `?` can't
   let the user past.
7. **One error type.** `DeviceError` has `Unsupported`, `NotDeclared`,
   `PermissionDenied`, `NeedsUserGesture`, `Unavailable` (no camera, radio
   off), `Busy`, `Stopped` and `Platform { code, message }`. An API adds its own
   enum around it only for a case apps act on, such as a biometric lockout.
   Messages say what to change, for example the line missing from
   `Incular.toml`.
8. **Defaults first.** The plain call does the common thing. Options are
   builders: `camera::open_with(CameraOptions::new().front())`.
9. **Testable without a device.** Every API talks to an installable backend.
   A test installs a fake one that answers, denies, or sends frames.

## 3. Differences between systems

- **Everything compiles everywhere.** App code needs no `cfg`. A call the
  system can't do returns `Unsupported` at once; nothing pretends to work.
- **Ask before showing a button.** Each module has a synchronous
  `capabilities()` with one `CapabilitySupport` field per operation, not one
  flag for the module: Bluetooth on the web can connect but not scan. It never
  prompts. It says what the system can do, not whether a camera is plugged in.
- **System-only settings have a named place.** `.android(|a| a.channel("news"))`
  exists on every target and says in its docs that others ignore it. An
  ordinary option that the system can't honour is an error.
- **Three differences no wrapper can hide**, so the API shows them:
  - In a browser, prompts and pickers need a gesture (`NeedsUserGesture`).
    Silence is not consent: with a timeout of 0, Chromium answers a location
    request before it asks the user.
  - Browsers, Android and Wayland let the *user* choose the screen to capture.
    So the portable call opens the system's chooser; naming a display is an
    extra where `capabilities().choose_display` allows it.
  - Phones and browsers stop or suspend apps. Only registered background work
    runs then (§6).

## 4. Where the code lives

| Kind | Home | Which |
| --- | --- | --- |
| Shared types: `DeviceError`, `DeviceFuture`, `DeviceEvents` | `incular-platform`, module `device` | — |
| Services tied to the event loop, launch or activity | contract in `incular-platform`, native half in each shell crate | permissions, clipboard, links, share sheet, network, icon shortcuts, badge, store review, notifications, files |
| Hardware with large dependencies | a crate of its own, behind a facade feature | `incular-biometrics`, `incular-bluetooth`, `incular-camera`, `incular-screen-capture`, `incular-codec` |
| Background work | contract in `incular-platform`, entry points in the mobile shells | background |

An app that doesn't turn `camera` on compiles none of it, and has no camera
symbols for App Review to ask about. The crates are created with their first
working code, not ahead of it.

A hardware crate depends on `incular-platform`, and on `incular-android` or
`incular-ios` for that target only, to reach the native context of MOBILE.md
§11.1. Its Kotlin ships through `package.metadata.incular.plugin.android`,
which the CLI already reads. Apple code uses `objc2`, so no Swift is built.

**Foundation still missing:** `DeviceEvents`; a way to reach the UI thread and
the Tokio handle without a context; on Android an attached JNI environment from
any thread, the current activity, activity results and new intents; on iOS the
view controller to present from; and the installable fakes.

## 5. Permissions

The permissions thread owns `incular::permissions`: `status`, `request` and
`open_settings`, with `PermissionStatus::NotRequired` for systems that have no
such prompt.

- **An API asks for what it needs.** `camera::open()` prompts if the user was
  never asked, as browsers and iOS do anyway. Call `permissions::request` first
  only to explain why. A refusal is
  `DeviceError::PermissionDenied { can_ask_again }`, and
  `permissions::open_settings` is the way out.
- **Looking never prompts:** `capabilities()`, `status()` and listing.
- **System pickers need none.** `files::open`, the photo picker and
  `camera::take_photo` through the system's camera are preferred over access to
  everything.
- **Only what is used.** On iOS and macOS each permission is a Cargo feature,
  because Apple rejects apps that contain the code without its usage text. A
  hardware crate turns on the one it needs. It also adds its own `Permission`
  variant, such as Bluetooth, if there is none yet.
- **Declared once.** The `[permissions]` table of MOBILE.md §12.2 generates the
  manifest and `Info.plist` entries. Until it exists, apps list Android names
  and `Info.plist` texts, and a missing one is `NotDeclared` instead of a crash.

## 6. The APIs

Names are the target; each piece may refine its own. *No* means `Unsupported`.

### Links

`links::open(url)`, `links::incoming() -> DeviceEvents<Url>`. The link that
started the app comes first. `Router` receives the same links without code.

| Android | iOS | macOS | Windows | Linux | Web |
| --- | --- | --- | --- | --- | --- |
| intents, `onNewIntent` | scene URL contexts, universal links | `openURLs` (exists) | registry scheme, single instance | `.desktop` handler, portal to open | the page's address; `window.open` needs a gesture |

`[links]` in `Incular.toml` declares schemes and domains. On the web, any link
to the site opens the app. Custom schemes are an extra there: desktop Chromium
and Firefox offer `registerProtocolHandler`, Safari and phones don't.

### Clipboard

`read_text()`, `write_text(text)`, `read(request)`, `write(transfer)`, using the
existing `DataTransfer`. Reads are futures because the browser's are. Mobile
gains HTML, images and files. `changes()` is offered where the system reports
changes; macOS has only a counter, so it is checked when the app becomes
active, not on a timer. On the web, Chromium reports changes since version 144;
Safari and Firefox don't. Text fields keep their synchronous path.

### Files

`files::open(filter) -> Option<PickedFile>`, `open_many`, `save(name, bytes)`,
`pick_folder`, `pick_photos`. A `PickedFile` has `name`, `size`, `read`,
`read_stream`, and `path() -> Option<&Path>`. App storage is
`files::app_data()` and `files::cache()`, a directory handle with async `read`,
`write`, `list` and `remove`; writes replace the file atomically.

| Android | iOS | Desktop | Web |
| --- | --- | --- | --- |
| Storage Access Framework, Photo Picker | document and photo pickers | dialogs (exist) | file input and download everywhere, the File System Access pickers where present; app storage in the origin private file system |

### Notifications

`Notification::new(title).body(..).action(id, label).show()`, `.at(time)` to
schedule, `notifications::cancel(id)`, and `notifications::responses()`, which
also delivers the tap that started the app. It replaces the desktop-only
`ApplicationShellService::show_notification`.

Android and iOS schedule in the system. macOS does too. Windows can for a
registered app. Linux and the web only show now, so `.at()` is *no* there: a
timer that dies with the app would be a false promise. Chrome tried scheduled
notifications for the web and gave them up. A web app that needs them sends a
push from its server, which is a later API.

### Biometrics

`biometrics::verify(reason) -> Verified`; `BiometricError` adds `Cancelled`,
`NotRecognized`, `NotEnrolled` and `LockedOut`. A closed prompt is
`Err(Cancelled)` (rule 6): with `Ok(None)`, `verify(..).await?;` would let in
anyone who presses Cancel.

| Android | iOS, macOS | Windows | Linux | Web |
| --- | --- | --- | --- | --- |
| `BiometricPrompt` | `LAContext` | Windows Hello, for the app's window | fprintd, with our own prompt text | the browser's passkey prompt (WebAuthn), over HTTPS or on localhost, from a gesture |

On the web, the first check makes a passkey and later ones ask for it. Proving
a login to a server needs a server; asking the person at the device does not.
The answer must carry the "user verified" flag. The browser always accepts a
PIN too and doesn't show the reason, and `capabilities()` says both.

This is a check on screen, not protection for a secret. Protecting one needs
a key the system releases after the check, which belongs with secure storage.

### Bluetooth

Low Energy, as the central: `scan(filter)`, `connect(id)`, then `services`,
`read`, `write`, `subscribe` on the connection. Operations on one connection
queue inside the framework, because Android runs one at a time.

Web Bluetooth exists in Chromium browsers only, and shows the browser's chooser
instead of a scan. So `bluetooth::choose(filter)` is there where
`capabilities().choose` is set and `scan` where `capabilities().scan` is.
Everything after finding the device is the same. Scanning and finding known
devices again are still behind a flag in Chromium. Safari and Firefox have no
Web Bluetooth, so there it is *no*.

### Camera

Built: see [`incular-camera`](../crates/incular-camera/README.md). Still
missing are `record(..)`, which needs the codecs, frames at a small size of
their own for analysis, and Linux cameras that only PipeWire knows.

### Screen capture

`screen_capture::start() -> Option<ScreenCapture>` after the system's chooser,
with `texture()` and `frames()`; `screenshot() -> Option<Image>` for one.

| Android | iOS | macOS | Windows | Linux | Web |
| --- | --- | --- | --- | --- | --- |
| `MediaProjection` | ReplayKit, the app itself; the whole device needs an extension, later | ScreenCaptureKit | Windows.Graphics.Capture | ScreenCast portal and PipeWire, X11 as fallback | `getDisplayMedia`: desktop browsers, and iOS from Safari 27; not on Android |

Android 14 asks for consent on every session, allows one virtual display per
consent, and requires a foreground service of type `mediaProjection`.

### Codecs

`codec::VideoDecoder`, `VideoEncoder` and the audio pair: packets in, frames
out, with `codec::supports(config)`, which is a future because the browser's
answer is. Frames are GPU handles; `to_rgba()` is the explicit slow way.

MediaCodec with a surface, VideoToolbox, Media Foundation with D3D11, VA-API
through GStreamer (which the Linux player uses already), WebCodecs. WebCodecs is
missing in Firefox for Android and was partial in Safari before 26. Playing a
file or stream doesn't need it: the video player uses the browser's own.

### Background work

```rust
fn main() {
    background::register("sync", |task| async move { sync(task).await });
    background::schedule(Schedule::new("sync").every(Duration::from_hours(6)).needs_network());
    incular::run(app()).expect("run application");
}
```

Registration comes before `run`, since the system may start the process only
for the task, with no window. `background::finish(title, future)` keeps work the
user started going after they leave: a foreground service on Android, a
`BGContinuedProcessingTask` on iOS 26, which must report progress.

Android uses WorkManager and iOS `BGTaskScheduler`; both choose the moment.
Desktop and web run schedules while the app or page is open, and
`capabilities()` says so. `finish` works there too, for as long as it is open.

Chromium can also run a closed web app: once when the network returns
(Background Sync), and now and then if the app is installed (Periodic
Background Sync; the browser picks the times). Both call a service worker,
which has no page or window. The plan is to load the same wasm module there,
run the registered task, and let `run` return without an app, as on Android.
This is untested, so piece 13 starts with a trial of it. Safari and Firefox
have neither, so there schedules stop with the page.

## 7. waterkit

Read at commit `55d17ed` of <https://github.com/water-rs/waterkit>. These
findings come from reading the source, not from running it.

**License.** MIT or Apache-2.0, our choice. Take it under Apache-2.0, Incular's
own license: a copied file keeps its copyright, says that it was changed and
where it came from, and the crate that has it ships the license text and names
waterkit in its README. waterkit has no `NOTICE` file. Prefer learning the
native call sequence to copying: its code is built on its own reactive types
and `blocking` threads.

| Item | Worth reusing | Bugs | Slow paths |
| --- | --- | --- | --- |
| Clipboard | X11 `INCR` transfers, Windows delayed rendering, Android file provider | the web has text only, and a failed write is only logged | macOS watch wakes every 100 ms |
| Links | the macOS Apple event handler | iOS never delivers a link, because its observer does nothing; Windows and Linux see only the arguments at launch, never a later link; Linux says it can open any address | an Android thread reads the intent every 250 ms, and a repeated link is dropped |
| Permissions | the web backend | Windows and Linux call the camera and microphone `Granted` without looking; on Windows a location *check* prompts | — |
| Notifications | iOS and macOS responses, the Windows backend | on Android an action only opens an address and the app never hears of it, and the icon is always a stock one | — |
| Files | IndexedDB error mapping | the web cannot copy a picked file by path; name search and write can race | whole files in memory |
| Biometrics | error mapping on Android and Apple | Windows uses the call Microsoft says desktop apps can't use; Linux listens after starting, takes "try again" as failure and never sends `VerifyStop`; Android reports hardware as available with nothing enrolled | — |
| Bluetooth | Apple, Windows and Android callback plumbing | Linux ignores the scan filter, assumes `hci0`, and misses devices the system already knows; Android has no operation queue, so overlapping calls fail; no web | Linux "subscribe" reads the value every 200 ms and loses changes in between; a thread per call |
| Screen capture | ScreenCaptureKit stream | no web; Windows and Linux streams ignore their settings | Windows and Linux take a full screenshot per frame, on the caller's thread, then upload it; Android copies every frame through a Java array, sleeps between frames, and keeps the old frame when behind |
| Camera | Android `AHardwareBuffer` import, Apple zero-copy frames, UVC colour defaults, MJPEG tables | no web | desktop copies each frame on the CPU and makes new textures for it |
| Codecs | Apple and Android timestamps, bitstream parsing | no web; Linux has software AV1 only | Windows decodes to CPU memory; the Android encoder copies byte by byte and waits up to 100 ms on the caller |
| Background | iOS scheduler | Android schedules a job but the app must write the service that runs it | — |

The rest of its list, and what to do with it:

| Item | Plan |
| --- | --- |
| Audio and video playback, menus, global shortcuts, dialogs, locale | Incular has them. Audio recording is on the roadmap. |
| Haptics | Built: `haptics::play`, next to `screen::keep_on`. Patterns of an app's own are a small later addition. |
| Location, sensors, share sheet, secure storage | Worth doing next, to the same rules. Secure storage pairs with biometrics. |
| Location | Built: [`incular-location`](../crates/incular-location/README.md). In the background, and areas to enter or leave, are still missing. |
| Sensors, share sheet, secure storage | Worth doing next, to the same rules. Secure storage pairs with biometrics. |
| Share sheet | `incular::share`, for sending. Receiving what others share is a later addition. |
| Location, sensors, secure storage | Worth doing next, to the same rules. Secure storage pairs with biometrics. |
| System state (network, battery, heat), speech, contacts, calendar, NFC, passkeys | Later, on demand. |
| Network state | `incular::network`. Queries resume with it. |
| System state (battery, heat), speech, contacts, calendar, NFC, passkeys | Later, on demand. |
| Store purchases, wallet, health, one-time codes, translation, vision, desktop automation | Out of scope for now: tied to one vendor or a narrow need. |

## 8. Order of work

Permissions come first and bring `DeviceError` and `DeviceFuture`.

| # | Piece | Needs | Mostly touches |
| --- | --- | --- | --- |
| 1 | Foundation (§4) | permissions | `incular-platform`, shells |
| 2 | `[permissions]` and `[links]` tables | — | `tools/incular-cli` |
| 3 | YUV and imported GPU frames in external textures | — | `incular-rendering`, `incular-wgpu` |
| 4 | Links | 1, 2 | shells: launch and intents |
| 5 | Files | 1 | shells: pickers; the dialog service |
| 6 | Clipboard | 1 | shells: clipboard files |
| 7 | Biometrics | 1 | new crate |
| 8 | Bluetooth | 1, 2 | new crate |
| 9 | Notifications | 1, 4 | shells: launch and intents |
| 10 | Camera | 1, 2, 3 | new crate |
| 11 | Screen capture | 1, 3 | new crate |
| 12 | Codecs | 1, 3 | new crate |
| 13 | Background work | 1, 2, 9 | shells: start without a window; CLI |

At the same time, without real conflicts:

- **First:** 1, 2 and 3.
- **Then:** 4, 5, 6, 7 and 8. 4 and 9 edit the same launch code, so 9 waits.
- **Then:** 9, 10, 11 and 12. 10 sets the frame type that 11 and 12 use, so
  merge it first.
- **Last:** 13.

Every piece adds a line to the workspace `Cargo.toml`, the facade,
`specs/architecture.json`, the docs index and the CHANGELOG. Those merge
conflicts are small and expected.

A piece is done when it works or reports `Unsupported` on all six systems, has
a fake and tests, a docs page, and names the systems it was really run on.
Web prompts must be tried in a browser: only that shows whether the gesture
survives.

## 9. Sources for platform rules

Checked on 2026-12-29; check again before building the piece.

- [Web Bluetooth](https://caniuse.com/web-bluetooth),
  [WebCodecs](https://caniuse.com/webcodecs),
  [background sync](https://caniuse.com/background-sync),
  [periodic background sync](https://developer.chrome.com/docs/capabilities/periodic-background-sync),
  [`getDisplayMedia`](https://caniuse.com/mdn-api_mediadevices_getdisplaymedia),
  [`clipboardchange`](https://caniuse.com/wf-clipboardchange),
  [`registerProtocolHandler`](https://caniuse.com/registerprotocolhandler)
- [Web Bluetooth status in Chromium](https://github.com/whatwg/bluetooth/blob/main/implementation-status.md),
  [notification triggers, ended](https://developer.chrome.com/docs/web-platform/notification-triggers)
- [Android media projection](https://developer.android.com/media/grow/media-projection)
- [`UserConsentVerifier` in desktop apps](https://learn.microsoft.com/en-us/uwp/api/windows.security.credentials.ui.userconsentverifier?view=winrt-26100)
- [fprintd device interface](https://fprint-freedesktop-org-domdomegg-e7f72c563dee3c22e26dbe59524664.pages.freedesktop.org/fprintd-dev/Device.html)
- [Background tasks on iOS 26](https://developer.apple.com/videos/play/wwdc2025/227/)
