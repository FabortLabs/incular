# An offscreen portal anchor does not hide its on-screen popup

Both pinned originals in `widgets/overlay_portal_test.dart:3215,3269`
passed. In a cached scroll row, the semantic anchor has its own
800 × 10 extent, and the popup has its own 10 × 10 extent at the
view origin. The comparison uses logical extents: Flutter reports
the anchor rectangle locally, while the retained tree exposes
world-space bounds.

When a kept-alive row leaves the scroll cache, the first native
pass correctly dropped the anchor's paint and semantics but
incorrectly dropped the popup's as well. The retained compositor
now publishes a detached, still-open popup in the overlay from
its existing layer and world transform; the parked row itself
does not paint. Its popup semantics remain reachable outside the
parked row. Explicit semantics exclusion is preserved.

The real list fixture jumps from offset 10 to offset 0. Both
widget elements stay mounted. Only the visible popup paints and
remains accessible, and it still handles a tap. Returning to
offset 10 restores the anchor with the same IDs and does not
paint a duplicate popup. Closing it then removes its overlay
and semantic node. Forty-nine focused portal, tooltip, sliver
keep-alive and accessibility tests passed.
