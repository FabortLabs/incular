# Shared app data and key-local rebuilding

All three original `widgets/shared_app_data_test.dart` registrations
(:9, :131, :171) passed against the pinned reference. The Rust
fixtures mount the real scope and click through the native input path.
They verify initial labels, exact per-reader build counts, equal-value
writes producing no rebuild, and a nested provider whose value stays
unchanged after a tap writes to the outer app provider. Tapping the
nested label then changes only its own value.

Previously `WidgetsApp` did not supply a store at all, so its two
original app-shaped cases could not read or update a scoped value
without an extra wrapper. It now mounts a store above its builder,
route, and title. The same live store survives locale changes, while
independent mounts of a cloned immutable descriptor do not share data.
Rust event callbacks capture the nearest store instead of retaining a
build context. The native keys in these exact originals are strings;
this is not a comparison of all possible Dart object keys or null
initializers.

The three focused runtime targets passed 18 cases, including the two
supplemental lifecycle controls.

The two focused inherited-data dependency tests also passed.

## Typed keys and null values

Two supplemental Flutter probes exercise the mounted behaviors not
asserted in the original string-key cases. Two distinct object
identities keep separate values; reconstructing an equal value key
updates the same cell and its reader. A null result invokes its lazy
initializer again on a second read. Storing a non-null value stops
initialization, clearing it resumes initialization, and clearing it
again causes no rebuild.

Rust exposes the same contracts through `SharedAppDataKey::from_key`
and explicitly nullable getter/setter methods. The original string
convenience remains intact. Both upstream probes and all seven
runtime cases passed; these supplemental probes add no original-case
credit.
