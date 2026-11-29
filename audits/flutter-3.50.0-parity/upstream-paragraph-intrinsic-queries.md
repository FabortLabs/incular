# Paragraph and ListBody intrinsic queries

All four originals in pinned
`packages/flutter/test/rendering/paragraph_intrinsics_test.dart`
passed by exact name.

The retained paragraph and its single-child ListBody report matching
minimum/maximum widths and heights with infinite, narrow, and zero
arguments. Changing the mounted ListBody's axis retains the same
render objects, and querying them does not perform an additional
layout. ListBody previously did not answer these intrinsic queries.
It now forwards the dimension and supplied opposite-axis extent to
each child. The pinned authored two-child probe confirms the less
obvious contract: a vertical ListBody takes the maximum for both
dimensions (30×40), whereas a horizontal one sums both (40×60).

With the pinned font, assigning a 2× scaler changes the same
paragraph's maximum intrinsic width from 110 to 220. Capping five
hard-separated lines at one changes intrinsic height from 50 to 10.
A 100-pixel forced strut changes height from 10 to 100. The three
checks execute before live layout and would detect stale values after
a configuration change. The authored Flutter probe and all seven
focused native tests passed. No workspace suite was run.
