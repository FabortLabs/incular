# Live layout dimensions for varied sliver extents

Flutter 3.50.0's pinned `widgets/list_view_test.dart:974,1000,1190` all passed
on Linux. The native mounts exercise the declared item count, separated
item/separator indexing, and the same lazy child windows for forward and
backward scroll jumps. The jump original has no item count; the Incular test
uses a declared million-row bound. This is not an unbounded-list match.

The added Flutter reference checks the exact values delivered to the varied
extent callback after the first layout, a scroll, a viewport resize and a
retained header changing height from 50 to 80. Incular checks the same tuple
(local scroll offset, preceding scroll extent, main-axis viewport extent,
and cross-axis extent), plus tight item rectangles. Explicit header sizes
are known before the downstream callback, avoiding provisional values from
a guessed size or the previous layout. A callback returning no extent stops
child materialization at that index.

The exact prefix is computed only as far as needed to locate and cover the
cache window, with the unseen finite tail estimated until its extents are
queried. The million-row test requires nine extent queries on initial layout
and checks successive materialization windows without constructing the
unseen rows. Offset-dependent extents may need a fresh prefix on scroll.

Verification: three pinned upstream cases, one authored pinned Flutter
probe, five mounted Incular layout-extent tests and eleven neighboring
viewport-direction tests all passed.
