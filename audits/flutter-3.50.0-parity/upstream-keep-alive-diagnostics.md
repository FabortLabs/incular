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
than Flutter's full string dump. Three focused native keep-alive
behavior and diagnostic targets passed.

## Typical ancestor diagnostic

The unchanged pinned :42 test asks a disabled, unmounted `KeepAlive`
for its diagnostic description. Incular now returns the same
`SliverWithKeepAliveWidget or TwoDimensionalViewport` description
through `KeepAlive::debug_typical_ancestor_widget_description`. The
native test compares the actual returned text with the request disabled
or enabled and checks that the read does not change the request. The
original and all six selected Rust tests passed, including real
two-dimensional retention, release, and editor-focus controls.

## Enabling a live request does not require layout

The [pinned counted sliver](reference-probes/test/live_sliver_keep_alive_layout_test.dart)
does not lay out again when its mounted first row asks to stay alive.
The same row parks after a scroll to 300 px. Withdrawing the request
while parked does trigger collection on the next layout, without
changing the scroll offset.

Incular's native variable-list baseline performed one additional
layout merely to enable the request. The built-in cache now records
the request without invalidating layout in that direction. Its live
variable-list, fixed-list, and grid controls verify no new layout on
enable, retained offscreen identity with no published semantics, and
eviction on withdrawal. Other request kinds and the custom sliver
contract are unchanged. This authored comparison adds no original
registration.

The pinned probe and 24 focused native retention tests passed.
