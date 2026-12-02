# Keep-alive list diagnostics

Pinned Flutter 3.50.0 (`ab2912035e160d9cad6306df307576da6128ebdb`)
`widgets/keep_alive_test.dart:196` passed. Its render tree calls out live
children 0–2 initially and 4–7 after two 1,000 px scrolls. It labels
retained children 0 and 3 as kept alive but not laid out.

Incular's viewport debug snapshot now reports those categories
separately. A mounted 600 px viewport with 400 px rows and a 250 px
cache verifies the same index lists after equivalent controller jumps.
The two parked rows retain their original element identities and
neither appears in published accessibility. Clearing row 0's keep-alive
request releases it without changing the laid-out indices. Aggregate
materialization metrics still count parked rows as retained entries.

The categories match, but Incular exposes typed viewport data rather
than Flutter's full string dump. The pinned :42 diagnostic naming test
also passed; the exact Dart typical-ancestor description has no native
counterpart in this slice and earns no pairing credit. Three focused
native keep-alive behavior and diagnostic targets passed.
