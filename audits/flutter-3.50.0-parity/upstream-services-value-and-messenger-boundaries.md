# Browser keys, restoration values, and messenger initialization

The last five unreviewed service registrations ran and passed on
the pinned Flutter reference.

- `keyboard_maps_test.dart:9` is paired. The native Web raw-key
  path treats the literal KbdIllumDown as unidentified, with an
  unknown Web-plane identity, not a known USB usage. The same
  decoder maps KeyA to its real physical HID usage. These sample
  real key behavior, not just the presence or absence of a table
  entry.
- `restoration_test.dart:343` is partial. Native writes every
  reference-supported scalar and list plus both maps through a real
  restoration bucket, flushes and decodes the standard wire bytes,
  and preserves integer keys and booleans without turning the
  inner map into JSON string keys. Arbitrary Dart Object and
  Widget values are outside the Rust wire enum, so the native API
  has no equivalent runtime dynamic-object debug predicate.
- `set_method_call_handler_test.dart:13` is partial: a newly
  supplied inbound messenger can clear the method handler,
  buffer a method packet, and later install a real decoder and
  reply without a widget runtime. The Dart default-messenger assertion
  is intentionally not applicable to an explicitly supplied Rust
  messenger.
- `use_platform_channel_without_initialization_test.dart:13`
  remains reference-only. There is no native implicit binding
  singleton getter, so its exact debug assertion and message do
  not transfer.
- `mouse_tracking_test.dart:11` now pairs; see Live mouse tracker annotations below.

All 36 focused native cases passed, and only the exact browser code
regression adds an original registration to the paired count.

```sh
cargo test --locked --offline -j1 -p incular-gestures \
  --test flutter350_web_raw_keyboard -- --test-threads=1
cargo test --locked --offline -j1 -p incular-platform \
  --test flutter350_inbound_messenger --test flutter350_restoration_writable_buckets \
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
