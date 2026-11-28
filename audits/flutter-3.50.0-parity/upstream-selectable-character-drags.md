# Character-precise SelectableRegion mouse drags

Five pinned cases in `widgets/selectable_region_test.dart` passed:
single-label desktop and mobile variants (1792, 1839), forward and
backward cross-label selection (2603, 2863), and disabled selection
containers (2815). The native tests use physical mouse events at
actual shaped byte boundaries and the exact reported content range.

A forward and reverse drag in one label preserves the original anchor.
After releasing and pressing again, moving below the line selects to
its last offset. Crossing three labels selects whole intermediate
labels but preserves the partial endpoints. Dragging through a disabled
middle label skips it without dropping the first label's range; the
disabled label never registers. Twelve focused native tests passed.
The mobile target checks use a physical mouse, not a touch contact.
