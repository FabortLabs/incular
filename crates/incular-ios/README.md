# incular-ios

## Architecture and support

| Contract | Status |
| --- | --- |
| Ownership | iOS embedder shell: UIKit scene, Metal view, touch, safe areas, lifecycle and semantics adapter. |
| API class | backend; re-exports and path overrides follow the [architecture contract](https://github.com/FabortLabs/incular/blob/master/system-design/ARCHITECTURE.md). |
| Support | Partial; surfaces, touch, safe areas, lifecycle, text input, system settings and bars, VoiceOver, Full Keyboard Access and embedded native views run on iOS 16+. Runtime permissions work for camera, microphone, location and notifications. |

iOS platform integration for Incular.

- `incular::run` calls `run_application`, which starts `UIApplicationMain`
  with Rust-defined `IncularAppDelegate` and `IncularSceneDelegate` classes.
  The bundle's `Info.plist` must name `IncularSceneDelegate` in its scene
  manifest; `cargo incular` generates one.
- `IncularView` is backed by a `CAMetalLayer`, drives an
  `incular_mobile::MobileEngine` from `CADisplayLink`, and forwards touches,
  safe-area insets and scene lifecycle.
- VoiceOver, Switch Control, Speak Screen, Voice Control, Full Keyboard Access
  and UI tests see the semantic tree as accessibility elements, as in Flutter.
  What they are told is decided in the `accessibility` module, which runs on
  any system; UIKit's objects only ask it. Lists are scroll views to them, and
  text fields pass `UITextInput` on to the view that has the keyboard. UI tests
  find an element by its `Semantics::identifier`.

- Apple Pencil writes in fields with and without the focus (Scribble). The
  input view lies over its field on an iPad for it, and answers UIKit's
  questions about carets and selections from the laid out characters.

- Under a mouse or trackpad an iPad shows a beam over text and hides the
  pointer for `MouseCursor::Hidden`. iPadOS has no shapes for the other
  cursors, which leave the system's round pointer.

- iOS fills and saves a form with a password as a whole, so each field of its
  `AutofillGroup` has a hidden input view while the form is open.

- Restored state survives if iOS ends the app in the background. With
  `RestorationConfig::forget_when_closed` it is dropped if someone closed the
  app: a mark in the `UISceneSession`, which iOS keeps only in the first case,
  tells them apart.
- A `UiKitView` widget shows a view from `native_views::register_view_factory`,
  or of the UIKit class its type names. It sits above the Metal layer, clipped
  to its slot. As in Flutter's embedder, gesture recognizers on it hold its
  touches back until Incular's gestures have decided.
- The `media` feature plays videos and sounds with `AVPlayer`
  (`incular_host::install_media_player`, shared with macOS).
- `native::view_controller` is the controller to present another from, for crates
  that call UIKit.
- `incular::clipboard` carries text, HTML, images and files through
  `UIPasteboard`, on a background thread. Pasted files are copied into the
  temporary directory.
- The `permission-*` features answer `incular::permissions`
  (`incular_host::install_permissions`, shared with macOS). A permission without
  its feature or its text in `Info.plist` answers `NotDeclared`.
- `incular::files` uses the document picker and the photo picker, one at a time.
  Picked files are copies that go when the last `FileHandle` does; a picked folder
  is used in place, and its handles hold the access to it. Photos arrive as JPEG
  instead of HEIC.
- Links arrive at the scene, when it connects and later: own schemes as URL
  contexts, web addresses as user activities. `links::open` answers
  `Unavailable` when no app takes the address.
- `incular::share` shows a `UIActivityViewController`, on an iPad in the middle of
  the screen.
- `incular::network` goes through `NWPathMonitor`
  (`incular_host::install_network`, shared with macOS).
- `incular::icon_shortcuts` are shortcut items whose type is their link. `incular::badge`
  first looks whether notifications are allowed.
- `incular::notifications` goes through the notification center
  (`incular_host::install_notifications`, shared with macOS), with the
  `permission-notifications` feature.
- `incular::background` runs tasks while the app does and asks
  `BGTaskScheduler` to start the app for them later. `finish` uses a
  `BGContinuedProcessingTask` from iOS 26 on and the half minute of
  `beginBackgroundTask` before. Both need what `[background]` in `Incular.toml`
  puts into the `Info.plist`; without it, tasks still run while the app does.

See `system-design/MOBILE.md` for the full design.
