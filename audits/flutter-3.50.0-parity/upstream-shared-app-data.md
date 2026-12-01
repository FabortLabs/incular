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
