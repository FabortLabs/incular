# AnimatedList.separated retained items and separators

The pinned Flutter 3.50.0 registrations at
`packages/flutter/test/widgets/animated_list_test.dart:750,1208` passed.
Native fixtures build real 100 px tiles in the 600×1800 reference
viewport and check their order and bounds. Initial rows and separators
alternate; single and batch inserts at the beginning, middle, and end
preserve that pattern. Beginning and middle removals use the following
separator's outgoing builder. Tail removal uses the preceding one.
No separator is created for a single row or an empty list. Bulk removal
holds all appropriate outgoing tiles before clearing them, including
the one-row case; positive out-of-range edits fail without mutation.
The Rust unsigned index/count types prevent negative arguments.

A dedicated overlap regression starts removing the first item and its
separator for ten seconds, then removes the new last item over 100 ms.
The new tail is computed from **live** slots, not the still-painting old
ones. Both outgoing items remain visible through the short motion, the
long one survives its completion, and the original middle item
ultimately remains alone. An independently supplied controller performs
the same logical operations without an extra handle or remount.

All 19 original registration sites in the pinned AnimatedList test file
now have individually verified native companions.
