# PageStorage addresses from mounted routes

Both original Flutter `packages/flutter/test/widgets/page_storage_test.dart`
registrations passed against the pinned engine. The corresponding Incular
frames verify an integer write/read before and after a retained rebuild; a
normal widget key does not become a storage key; an explicit integer
identifier survives replacement of that ordinary key and reads the updated
value. The explicit read before the replacement widget writes also verifies
that the replacement did not silently create a new bucket.

Previously only callers supplying a precomputed key chain could address the
bucket. `PageStorageBucket::{write_state_for_context,read_state_for_context}`
now derive the same closest-scope chain as scroll restoration, and
`PageStorageIdentifier::explicit` lives in a disjoint typed-key namespace.
`WidgetsApp` gives each mounted route instance its own retained bucket,
rather than requiring custom widgets to install one manually.

The authored Flutter probes at
`reference-probes/test/page_storage_context_reference_test.dart` exercised
a scoped key, an outer key that must be ignored, and an explicit integer
identifier with the same value as the leaf key. They also pushed the same
route twice and pushed again after popping; all three route instances first
read an empty bucket even though the home route used the same explicit
identifier. Both authored Flutter probes passed. All 14 focused Incular
tests passed across `flutter350_page_storage_context`,
`flutter350_scroll_page_storage`, and
`flutter350_widgets_app_initial_routes`.

The storage payload remains JSON-compatible Rust values rather than
arbitrary Dart objects; the original tests use integer payloads.
