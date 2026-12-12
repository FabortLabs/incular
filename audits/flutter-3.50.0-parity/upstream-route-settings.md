# Route settings and in-memory arguments

The pinned `routes_test.dart:123,128` originals passed. Rust reports
a one-line settings description and starts with no arguments. In
addition to the existing JSON API, a route can carry a shared
application object without serializing or reconstructing it; the
actual settings return the same allocation after navigation.

The mounted `ModalRoute::settings_of` comparison verifies that same
identity through a retained route. An internal scope or dependency
cache does not keep the object alive after route removal. A caller
that obtains an owned argument can of course keep it. Attempting
to persist opaque arguments produces an explicit serialization
error rather than dropping them silently, and ordinary JSON
settings keep their existing wire format.

All three direct settings cases, 102 navigation and route-result
controls, and 11 mounted dependency cases passed.

## Neutral declarative pages and the mounted route options

Both unchanged pinned `widgets/test_page_tester_test.dart:11, :25`
fixtures passed. The native declarative navigator mounts one Page 1
text node, and its mounted ModalRoute identifies the navigator's active
route. The configured page carries the actual PageRouteBuilder
presentation and transition into the declarative Page. Its mounted
route exposes /test, maintainState=false, fullscreenDialog=true and
allowSnapshotting=false. The new snapshot-policy getter reports
configuration, not that a renderer captured any particular frame.
The second pair retains a type difference: the Rust declarative
descriptor is not a Dart PageRouteBuilder subclass.

The targeted suite also exposed an incorrect expectation in an old
opaque-push test. A new pinned Flutter probe verifies that halfway
through a push, both the previous red marker and current green marker
paint, while the previous page's label is absent from the actual
semantic tree. The corrected native regression now checks the display
list for both markers, verifies only the current semantics, and checks
that the previous marker disappears after settling. The authored
case adds no registration credit. All 18 targeted native route tests
passed after correcting the assertion.

## Mixed route transition clocks

Pinned `widgets/routes_transition_test.dart:9` passed unchanged.
Its Material shell supplies the reference setup; no style or movement
curve is compared. The native neutral named routes use the exact
456 ms push / 567 ms pop overrides of the middle page and 450 ms
in both directions on the top page. At each middle sample, the real
mounted animation equals its own elapsed fraction, not a neighboring
route's duration. Each exit keeps its actual surface mounted at the
halfway value and retires it only after its reverse animation. The
completed visible sequence is /, /A, /B, /A, /.

Incular's built-in neutral transition harness is not the Material
transition classes or their motion. The comparison is a paired
architecture difference. All 41 focused named-route and reverse
transition tests passed.
