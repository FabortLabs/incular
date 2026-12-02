# Custom sliver paint positions after an overshooting drive

The exact `widgets/slivers_protocol_test.dart:20` passed. The
native comparison implements the original custom RenderSliver laws,
rather than substituting persistent headers. Normal slivers report
a 550 px scroll extent; the two overlapping slivers each report
200 px and may paint at least 100 px without advancing layout
by that amount. A nonpainting keyed mount in each native sliver
lets the test read its actual layout placement independently
of the local child offset.

The same 600 px viewport starts at 0 and has range 0 through 1,450.
A linear request to reach 10,000 px over 60 seconds stops at 1,450
without extending the range or leaving the drive active. The final
viewport paint positions are exactly 0, 0, 0, 0, and 50 px.
This pairs the original range and physical parent-data behavior
with actual retained geometry, not merely a check of trait names.

## Object-keyed rows through seven viewport changes

The unchanged `widgets/slivers_block_global_key_test.dart:66`
passed. The native fixture uses a raw Viewport, zero offscreen cache,
100 px rows and object-backed global keys around independently
mounted text state. Across forward order, reversed order, restoration,
removal, insertion, adjacent swap and a 120 px scroll, it compares
every visible row's real geometry and mounted state generation.

The first six frames contain six visible rows. The last has seven
at y = −20, 80, 180, 280, 380, 480, 580, with generations
2:3, 3:3, 5:1, 4:5, 6:1, 7:7, 8:7 in order. Previously visible
states survive a same-frame reorder; rows actually discarded beyond
the viewport get new state when they reappear. The native controller
drives the fixed offsets instead of replacing a Dart ViewportOffset
object; no generation or geometry tolerance was needed.
