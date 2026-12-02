# Widget preview startup and web targets

Pinned `widget_preview_test.dart:466` passed with the Flutter SDK's
test feature flag disabled, using a writable isolated HOME and pub cache.
It emits the specific instruction to enable Flutter Web and does not
record preview launch timing. Incular has preview project, source and
host components, but has no corresponding Flutter-style browser
launcher or web enablement flag. This registration is reference-only,
not a comparison with the native preview UI.

The three exact browser-target registrations (:1060, :1086, :1113)
were selected in a separate pinned run. Their generated projects failed
during Dart package resolution, before preview startup, with
`flutter_test from sdk ... the Flutter SDK is not available`. The
source expects no eligible target to exit, Chrome to win even when
listed after Edge, and Edge to be selected in the absence of Chrome.
These results do not show that any of those three assertions passed.
They remain open; the available retained Rust preview components do
not exercise a browser selection contract.

The successful isolated reference command was:

```bash
HOME="$PWD/.tmp/dot-home" PUB_CACHE="$PWD/.tmp/pub-cache" \
  bash audits/flutter-3.50.0-parity/run-reference-linux.sh tooling widget_preview_test.dart \
  'flutter widget-preview start exits if Flutter Web is disabled'
```
