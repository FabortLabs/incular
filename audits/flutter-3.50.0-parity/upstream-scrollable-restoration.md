# Scrollable restoration

## CustomScrollView and natural sliver rows

Pinned `widgets/scrollable_restoration_test.dart:10` and the supplemental
`custom_scroll_restore_position_test.dart` passed. The comparison mounts
50 natural 50 px rows under a 50 × 100 viewport with no extra cache.
At zero, tiles 0 and 1 are visible. At 525, only 10, 11, and 12 are
visible and their origins are -25, 25, and 75. A fresh viewport reading
the saved snapshot and a live viewport restoring that snapshot after a
reset both recover the exact same position and tile placement.

The Rust fixture exercises the public view-level restoration ID with
both an explicit controller and a replaced implicit controller. An
explicit snapshot takes precedence over a live controller handoff.
Unmounting removes the binding but leaves the saved offset intact.
The uniform leading sample seeds a restored seek without enumerating
the skipped prefix; a measurement-only guess previously displaced
tile 10 by 14 px even though the correct row was visible.
