# Baseline caching through decoration and padding

Pinned Flutter 3.50.0 (`ab2912035e160d9cad6306df307576da6128ebdb`)
`widgets/baseline_test.dart:43, :70` passed. `TestChip` and
`TestListTile` in these fixtures compose core widgets; neither is a
Material or Cupertino control.

The native counterparts mount the same decoration, constraints and
padding on a retained measured child. They record one detector layout
at mount, none on an unchanged frame, and one when a retained child's
baseline changes. The child reports 20 px, then 24 px; the proxy reports
24 px, then 28 px, including exactly 4 px of vertical padding. The
child's local top in the outer 100 px baseline shifts from 80 to 76 px
without remounting. The native metric is captured through a retained
layout-builder detector rather than Dart's virtual baseline callback.

Before the fix, the native decorated proxy dropped its child's measured
baseline and forced the outer baseline box to use the bottom-edge
fallback. The plain Container path already passed. A separate native
control changes a retained foreground decoration from content plus
painter to painter only. Both live and dry reads return the actual
20 px metric while the content exists and no baseline once it is gone.

Thirty-nine focused native tests passed across baseline caching,
layout builders, baseline proxies, and decorated/container layout.
