# incular-android

## Architecture and support

| Contract | Status |
| --- | --- |
| Ownership | Android embedder shell: JNI activity bridge, surfaces, touch, insets, lifecycle and semantics adapter. |
| API class | backend; re-exports and path overrides follow the [architecture contract](https://github.com/FabortLabs/incular/blob/master/system-design/ARCHITECTURE.md). |
| Support | Partial; surfaces, touch, insets, lifecycle, text input, system settings and bars, TalkBack and embedded native views run on Android 8.0+ (API 26). Runtime permissions work for camera, microphone, location and notifications. |

Android platform integration for Incular.

- The app's binary is linked as a shared object (`cargo incular` does this).
  `JNI_OnLoad` registers the native methods of `dev.incular.IncularNative`, and
  `IncularActivity` calls the binary's C `main` once it is created, so apps
  keep an ordinary `fn main` that calls `incular::run`.
- `incular::run` hands the application to `run_application`, which installs it
  for the shell. The shell drives an `incular_mobile::MobileEngine` from a
  `SurfaceView`, `AChoreographer` frame callbacks and a looper-registered wake
  pipe, and forwards logs to logcat under the `Incular` tag.
- Before `main` runs, the shell publishes the `JavaVM` and the application
  context through [`ndk-context`](https://docs.rs/ndk-context). Crates that
  call into Android read them from there, for example `webbrowser` to open a
  link.
- The `platform-verifier` feature (`incular/platform-verifier`) also
  initializes [`rustls-platform-verifier`](https://docs.rs/rustls-platform-verifier).
  HTTPS clients that verify through it, such as reqwest's default `rustls`
  backend, then use the device's trust store with no app code. Without it
  they panic on the first request. When the crate is in the dependency
  graph, `cargo incular build android` adds its Kotlin component to the generated
  Gradle project.
- The `media` feature (`incular/media`) plays videos and sounds
  with Media3's ExoPlayer, which `cargo incular build android` then adds. A GL
  thread turns the decoder's frames into RGB in an `ImageReader`, and the
  Vulkan renderer shows its hardware buffers without copying them. The OpenGL
  renderer, and drivers without the extension, copy them through the CPU.
- `incular::permissions` opens Android's prompts one at a time through the
  activity (`Permissions.kt`). Android reports a final refusal like a permission
  that was never asked for, so the shell remembers earlier refusals in its
  `dev.incular.permissions` preferences.
- `incular::files` uses the Storage Access Framework and, from Android 13 or with
  its update for Android 11 and 12, the photo picker (`Files.kt`). Picked files
  open as file descriptors, so Rust reads them without a copy through Java. In a
  picked folder Android finds documents by its own IDs, so a path takes one query
  for each name, and a write is not atomic. Access ends with the process or the
  next restart of the device.
- A link arrives as the `VIEW` intent of the activity and goes to the router and
  `incular::links`. `links::open` starts only activities that accept links from a
  browser (`BROWSABLE`).
- `incular::icon_shortcuts` are dynamic shortcuts (`IconShortcuts`) that view a link. With the
  `store-review` feature, `incular::store_review` asks Google Play (`StoreReview`).
- `Notifications.kt` shows notifications. Alarms wake its receiver for later
  ones, in a process that need not have the native library, and it sets them
  again after a restart. A tap starts the activity with a token that only the
  app knows, so that other apps can't fake a response.
- `BackgroundTasks.kt` has a job of Android's `JobScheduler` for each task of
  `incular::background`. A job may start the process without an activity: the
  shell then runs `main` and the engine as usual, and an activity that comes
  later shows that engine. `BackgroundWorkService.kt` is the foreground service
  of `background::finish`. Both need `[background]` in `Incular.toml`.
- `native` is for crates that call Android: a JNI environment on any thread
  that finds the app's classes, the current activity, `start_activity_for_result`
  and the intents that open the app. An answer survives an activity that Android
  recreates. An intent that Android repeats on restoring the app is left out.
- System settings follow Flutter's Android embedder: `nativeSettings` reports
  the night-mode flag as brightness, `fontScale` as text scale, bold text from
  the font weight adjustment (API 31+), reduced motion from
  `TRANSITION_ANIMATION_SCALE` of 0, and the `LocaleList` as BCP-47 tags. The
  values are sent at start, on resume and on `onConfigurationChanged`.
- Text input follows Flutter's `TextInputPlugin`. `IncularInputView` opens
  the soft keyboard for the focused field and reports the input method's
  whole editing state. A replaced connection no longer edits the active
  mirror, and the runtime rejects late edits or actions from its old client.
  Hardware keys go to key handlers and fields; copy and paste use the
  system clipboard.
- `incular::clipboard` carries text, HTML, images and files
  (`SystemClipboard`, on a background thread). Images and files cross between
  apps as `content:` addresses: `ClipboardProvider` serves what the app copied,
  and what it pastes is copied into its cache directory.
- `incular::share` opens the chooser (`ShareSheet`). `ClipboardProvider` serves the
  files too, without a copy of those that have a path.
- `incular::network` follows the default network (`NetworkWatcher`). It needs
  `ACCESS_NETWORK_STATE`, which `cargo incular` declares.
- Password managers see each field of the focused `AutofillGroup` as a virtual
  view (`AutofillFields`), fill them together and offer to save them.
- The status and navigation bar icons and colours follow `SystemUiOverlayStyle`:
  the style set on a window, or the annotation at the bar, is applied through
  `IncularNative.setSystemUiOverlayStyle` (API 30+ `WindowInsetsController`,
  `systemUiVisibility` below). Colours apply below API 35. iOS ignores it for now.
- The back button reaches the focused key handlers as `Code::BrowserBack`,
  then closes popups, then asks the pop-route observers, newest first.
  `Navigator` and `WidgetsApp` register themselves, so their routes pop
  without app code, and the predictive back gesture follows the top route.
  If nothing takes it, the activity finishes. Apps that keep their own route
  stack should register a `BackGestureObserver` rather than rely on a key
  handler, because a key handler hears back only while it is on the focus
  path.
- A finished activity keeps the Rust application alive in the process, so
  relaunching from the launcher resumes the same state, as Flutter does with
  a cached engine.
- Restored state survives if Android ends the process. With
  `RestorationConfig::forget_when_closed` it is dropped if someone closed the
  app, which the shell knows from the missing `savedInstanceState`.
- The Kotlin shell lives in `android/src/main/kotlin`; the CLI generates the
  Gradle project and manifest around it.
- TalkBack and other accessibility services see the semantic tree as virtual
  views, as in Flutter's `AccessibilityBridge`. All of it lives in the
  `accessibility` module, which runs on any system: Kotlin's
  `AccessibilityNodeProvider` only copies what Rust describes into Android's
  classes. A view is described when Android asks for it, and the semantic
  tree is only built while an accessibility service runs. `uiautomator` and
  Espresso find a view by its `Semantics::identifier`.

- An `AndroidView` widget shows a view that a Kotlin `PlatformViewFactory`
  makes, or that its type names by class. `PlatformViewHost` keeps the views
  in a layer above the surface, clipped to their slots, and gives them the
  original `MotionEvent`s of the touches that Incular lets them have.
  TalkBack walks into a view at its widget's place, and the views outlive an
  activity that Android recreates.

See `system-design/MOBILE.md` for the full design.
