# System password masking and input focus

The original `widgets/editable_text_cursor_test.dart:1135` passes on the
pinned Linux Flutter tester. A single platform insertion changes
`AA` to `AAA`. On Flutter's mobile test target the most recent input
briefly renders as `••A`. After toggling the platform's reveal preference
off, the next 500ms cursor tick paints `•••` and later ticks never
reveal the character again.

The native regression sends the same platform text-editing states into
a real focused editor under Android and iOS shortcut/target settings.
It identifies the actual glyph output against a plain `A` control.
Native paints only bullets immediately and at 500, 1000, 1500 and
2000ms. The retained editor remains primary focus, value `AAA`,
selection collapsed at 3; the secret is not lost or inserted into the
draw commands. Fourteen focused native tests also cover password
accessibility, cursor behavior and input-host reconfiguration.

**Partial, not paired:** Incular keeps the stricter always-masked
behavior. There is no native platform bridge that briefly reveals the
last inserted character only when the operating system allows it.
Do not infer parity for the positive reveal interval or enable a reveal
by default without a trusted host preference.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream \
  widgets/editable_text_cursor_test.dart \
  'password briefly does not show last character when disabled by system'
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_obscured_editor --test flutter350_password_editor_semantics \
  --test flutter350_editable_host_configuration -- --test-threads=1
```
