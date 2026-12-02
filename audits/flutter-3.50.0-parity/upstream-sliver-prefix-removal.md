# Returning to a removed fixed-extent prefix

Pinned `widgets/slivers_evil_test.dart:222` passed. The native fixture
replays the original touch drags on an 800 × 600 viewport with cache
extent zero, a 30-row delegate and 100 px fixed row extents. At offset
500, row 5 is exactly at y=0 and row 10 ends at y=600. After replacing
the delegate to omit indices 0–3, the 400 px reverse drag now settles
at offset 400: row 4 starts at y=0, row 9 ends at y=600, and none
of the removed rows is mounted. Row 5 keeps its element and render ID.

Before the fix Incular walked the requested range forwards, interpreted
the first missing leading row as the end of the list, and showed an
empty viewport at offset zero. The fixed-extent sliver now records its
previous active cache range. When that range still anchors the new
range, it probes newly requested leading candidates in reverse order
and requests a scroll correction rather than truncating the trailing
item count. This remains lazy and leaves ordinary trailing end
discovery unchanged. An additional native-only zero-index case
checks that the correction makes progress rather than retrying zero.

All 27 focused native prefix, extent, lazy-delegate and cache
geometry tests passed.
