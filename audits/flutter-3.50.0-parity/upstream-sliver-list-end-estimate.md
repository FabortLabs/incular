# Variable sliver-list end estimate

Pinned widgets/list_view_misc_test.dart:136 passed. For a five-child
delegate, sampling children 3 and 4 at leading 25 and trailing 26
returns exactly 26. Before the last child, the estimate extrapolates
using the sampled average; an unknown child count reports infinity.

The same counted-sample calculation runs in native layout once all
slots in that sample have real measurements. A mounted control with
fractional final rows confirms a 26 px content extent and the last
0.5 px row at 0.5 px inside a 1 px viewport scrolled to 25 px. Partial
layout passes keep the existing provisional estimate. This does not
add Flutter's optional delegate-specific estimate callback. All 39
selected native checks passed.
