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

## Static and custom ListView constructors

The pinned :31, :48, :63, and :80 originals passed. The mounted static
and custom-delegate lists preserve the exact offset, row coordinates,
and visible set through restart and live snapshot restore.

The :48 native builder now omits the count, as Flutter's does.
A sparse Fenwick index stores only measured rows and derives the
unmeasured extent arithmetically. The native range has a retained-ID
fence instead of Flutter's infinity, which does not affect the pinned
restoration assertions. A nullable natural list finds the actual 50-row
end after a 100-million-pixel jump in fewer than 40 calls. Controls
compare sparse and dense offsets after structural edits and verify
that a provisional four-billion-slot range enumerates only the one
measured slot. All 57 focused native tests passed.

## Separated ListView restoration

For :63, the initial comparison returned tiles 6, 7 and 8 instead of 10,
11 and 12 at 525 px. Unmeasured zero-height separators were provisionally
reserving the same space as items. A restoring sliver now learns
separate estimates when its measured item and separator samples each
agree. The chunk index stores parity counts instead of writing guessed
measurements; its seeks stay logarithmic in the number of chunks.

The mounted separated ListView now checks the same restart and live
snapshot stages at both 0 and 525, matching the visible rows and their
exact origins. Additional controls verify mixed measurements, chunk
edges, insert/remove/move changing slot parity, and a seek to slot
92,000 without recording any unmeasured rows. All 46 focused native tests
passed.

## GridView constructors

The five pinned originals :99, :117, :133, :153 and :171 and
their mounted native counterparts passed. The normal, uncounted
builder, custom delegate, fixed column count, and maximum extent
forms all preserve exact visible rows and coordinates at 525 px
through restart and in-place snapshot replacement.

The uncounted native builder lays out only the requested window.
Unlike Flutter's infinite default estimate it uses a finite
provisional fence imposed by scoped 32-bit row IDs. A nullable
builder discovered its actual 50-tile end after a 100-million-pixel
jump and corrected to 2,400 px with fewer than 40 callback calls.
That fence does not change anything asserted in the pinned
restoration case. The 20 focused native cases all passed.

## SingleChildScrollView

Pinned :189 passed. A native single-child viewport keeps the full
50-row Column mounted. Tiles 0 and 1 report origins (0, 0) and (0, 50)
at zero, and (0, -525) and (0, -475) at the saved offset. The same
origins and pixels are verified after a fresh mount and after
resetting the live viewport and restoring its saved snapshot.

The mount uses the public single-child restoration ID without
changing box layout or forcing sliver adapter behavior. The
restoration and driven-scroll focused targets passed (10 tests).

## Save restoration at the end of a scroll activity

Pinned :387 passed. A real native touch drag moves the viewport
from 0 to 525 px and shows tiles 10–12, but its saved data remains
identical while the contact is active. Releasing the same gesture
stores 525 px immediately, before a new layout or composition frame.

The mounted viewport binding defers in-range movement to its End
edge. Lower-level Incular controller bindings still store each
committed movement as before. An interrupted stale activity
cannot overwrite the new owning activity's snapshot. The activity,
wheel, header, and restoration controls passed.

## PageView stores logical pages

Pinned :233 and :260 passed, along with the authored
`page_restore_across_width_test.dart`. The view saves logical page
10, not its old 500 px coordinate. A fresh viewport places it at
500 px when 50 px wide and at 1,000 px when 100 px wide. Resetting
a mounted pager and restoring the old snapshot also selects tile
10, not tile 0.

The standard child list, custom-delegate, and uncounted builder
forms reproduce the entire sequence. The uncounted :246 builder
does not allocate a page table up front. An additional nullable
builder case discovered page 49 as its true end after a 100-million
pixel jump, using fewer than 40 builder calls. The native provisional
range is fenced by retained IDs rather than infinite, like the grid;
the restoration assertions do not depend on its exact value.

## ListWheelScrollView keeps intermediate pixels

Pinned :278 and :292 passed. The mounted native standard-child and
explicit-delegate wheels measure 50 px per item and restore 542 px
without snapping it to the nearest item. At zero, tiles 0 and 1
exist and tiles 10–12 do not; at 542 px those memberships reverse.
Both a fresh tree and a live reset/restore replay the same pixels
and membership. Raw render wheels keep their old behavior.
The 33 focused ordinary, signed, and restoration tests passed.

## NestedScrollView restores both positions

Pinned :311 and `nested_restore_pixels_test.dart` passed. In the
50 × 200 fixture, a 500 px touch drag collapses the outer pinned
header from 150 to 56 px. Independently persisted offsets are
94 for the outer viewport and 406 for the body; tile 10 replaces
tile 0 in view. A backwards drag expands the header and clears
both positions to zero. Fresh and already-mounted snapshot restores
recover the identical header height, body visibility and both
offsets. Both focused native nested-routing controls also passed.

All 18 registrations in the pinned scrollable restoration file now have
paired behavioral witnesses.
