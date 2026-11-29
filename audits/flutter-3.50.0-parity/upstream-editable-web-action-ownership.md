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
| Incular browser-mode runtime (web packet) | 1 / 1 | Collapsed at 0 |

The Incular fixture mounts the real editor and action scope, then
routes platform payloads through `FlutterKeyTransit`. The combined
transit also checks that the typed packet does not fire the action
before the raw packet joins it. The tests verify the controller and
primary focus after dispatch. The Android comparison passes. The
ignored web parity test fails on the two callback counts:

```sh
cargo test -p incular-runtime --test flutter350_editable_character_actions \
  both_web_key_transits -- --ignored --test-threads=1
```

Flutter puts a browser-delegating shortcut inside the default editor
scope, ahead of the ancestor action. This result is a framework ingress
difference, not a claim that trusted Chromium ArrowRight leaves the
visible caret in the wrong place. Incular's shipped DOM bridge forwards
keys from a placeholder textarea to the retained editor. Disabling the
runtime's web editing wholesale would break that path. A fix must
preserve trusted host editing and test it separately. This registration
remains a partial mismatch and adds no paired credit.
