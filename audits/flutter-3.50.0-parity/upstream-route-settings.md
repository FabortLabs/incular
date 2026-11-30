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
