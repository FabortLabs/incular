# Default character action ownership on web

Pinned Flutter `widgets/editable_text_test.dart:13179`, “ignore key
event from web platform”, passed both unchanged key-transit variants on
the native runner and in headless Chromium 131. They dispatch one
synthetic framework ArrowRight into an autofocused multiline editor
with an ancestor action overriding forward character motion.

| Framework runner | Ancestor action calls, raw / combined | Selection |
| --- | --- | --- |
| Flutter native (Android packet) | 1 / 1 | Collapsed at 0 |
| Incular native (Android packet) | 1 / 1 | Collapsed at 0 |
| Flutter Chromium (web packet) | 0 / 0 | Collapsed at 0 |
| Incular browser-mode runtime before repair | 1 / 1 | Collapsed at 0 |
| Incular browser-mode runtime after repair | 0 / 0 | Collapsed at 0 |

The Incular fixture mounts the real editor and action scope, then
routes platform payloads through `FlutterKeyTransit`. The combined
transit also checks that the typed packet does not fire the action
before the raw packet joins it. The tests verify the controller and
primary focus after dispatch. The Android comparison remains
unchanged. The web comparison is now a regular passing test:

```sh
cargo test -p incular-runtime --test flutter350_editable_character_actions \
  both_web_key_transits -- --test-threads=1
```

Flutter's default editor delegates plain horizontal arrows to the
browser before looking up the default character action. Incular now
does the same for explicit framework packets. The portable input
route used by the shipped DOM bridge still moves the retained caret
without invoking the ancestor's default action. This distinction is
necessary because the bridge uses a placeholder textarea, not the
full editor value. The native controls verify both directions and
confirm that an explicitly bound widget shortcut still runs.

The mounted Wasm replay failed on the original raw callback before
the repair and now passes raw, combined and host-portable delivery.
Both compatibility packets leave the caret at zero; the host packet
moves it to one, also without invoking the app action. These are
keyboard ingress checks in Chromium, not a change of rendering or
an assertion that all browser editing chords have been paired.
The pinned :13179 original now pairs.
