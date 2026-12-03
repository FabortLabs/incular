# Browser keys, restoration values, and messenger initialization

The last five unreviewed service registrations ran and passed on
the pinned Flutter reference.

- `keyboard_maps_test.dart:9` is paired. The native Web raw-key
  path treats the literal KbdIllumDown as unidentified, with an
  unknown Web-plane identity, not a known USB usage. The same
  decoder maps KeyA to its real physical HID usage. These sample
  real key behavior, not just the presence or absence of a table
  entry.
- `restoration_test.dart:343` is a paired language-boundary difference.
  The unchanged pinned original passes. Native checks every supported
  scalar, list and map using the actual codec; a real bucket flush then
  preserves all values, including integer keys and booleans. Its debug
  predicate rejects inputs that exceed the codec's nesting budget without
  dirtying the bucket. Flutter rejects arbitrary Object and Widget values
  at runtime; two native compiler tests verify that both an application
  object and a real Widget are rejected at the typed API boundary.
  Twenty-two focused bucket tests and both compiler controls passed.
- `set_method_call_handler_test.dart:13` is a paired mismatch.
  The pinned implicit channel rejects clearing its handler until the UI
  binding exists. An explicit native inbound messenger can clear the
  same-named handler, buffer a method packet, and later decode and reply
  without a widget runtime. Clearing it does not touch a second live
  messenger; the two reply with separate values to the exact same call.
- `use_platform_channel_without_initialization_test.dart:13` is a
  paired mismatch. The pinned implicit getter reports that the UI binding
  must be initialized and succeeds once it is. The native named channel
  has no implicit messenger getter. It sends on the caller's explicit
  transport on each invocation, even after a different transport is
  dropped. There is no hidden dependency on a widget binding.
- `mouse_tracking_test.dart:11` now pairs; see Live mouse tracker annotations below.

Both exact binding originals and the authored
`explicit_method_messenger_test.dart` passed. In the authored Flutter
control, explicit messengers also send before the binding exists and
keep same-named handlers isolated. Both sides use JSON envelopes in this
control. All 20 focused native inbound and method channel tests passed.

```sh
cargo test --locked --offline -j1 -p incular-gestures \
  --test flutter350_web_raw_keyboard -- --test-threads=1
cargo test --locked --offline -j1 -p incular-platform \
  --test flutter350_inbound_messenger --test flutter350_restoration_writable_buckets \
  -- --test-threads=1
cargo test --locked --offline -j1 -p incular-platform \
  --test flutter350_inbound_messenger --test flutter350_json_method_channel \
  -- --test-threads=1
```

## Live mouse tracker annotations

The pinned :11 comparison passes all three exact descriptions after
normalizing each engine's own short identity. Native descriptions
reflect actual enter/exit closures and the Grab cursor, keep an ID on
clone, and formatting never invokes a callback. Mounting the reusable
annotation on a mouse region routes one enter and one exit on actual
pointer moves. The cursor is Basic outside, Grab inside, and Basic
again after exit. All 32 focused mouse and cursor tests passed.
