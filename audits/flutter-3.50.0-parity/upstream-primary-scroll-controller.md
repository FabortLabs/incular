# Primary scroll controller selection

The provider defaults to the three mobile variants, Android, iOS,
and Fuchsia. A vertical ListView lacking an explicit controller
uses the inherited position in those variants, and not on Linux,
macOS, or Windows. Explicit primary attaches to a supplied scope
even on desktop. A nested view beneath that attachment sees no
primary controller to inherit and uses its own local position.

Five original registrations passed on pinned Flutter, including
all six platform variants of the mobile and desktop cases.
Incular previously published an unused environment value;
neither mobile nor forced-desktop ListViews attached to it.
The native selection now resolves against the inherited policy
during viewport lowering, without adding a render wrapper.
The descendants of a view that inherits it receive the masked
scope, and a change in eligibility rebinds the retained contexts.

Additional native controls switch Linux → Android → Windows,
exercise an explicitly eligible horizontal scope on Linux, and
verify an explicitly supplied position wins. For a fixed-extent
primary list, PageStorage restores and subsequently writes the
selected position, not the unused local controller. Restoring
into a still-provisional variable extent is a separate open case.
Default drag physics is covered separately below. Multi-position
controller support remains open.

Seven focused primary controls, the finite builder and storage
targets passed. The broader list target had the same 31 older
failures and no new ones.

## GridView

A default GridView leaves the primary request unset. It now applies
the same inherited selection as ListView: all three mobile variants
attach to the supplied scope, all three desktop variants leave it
local, and an explicit primary attaches even on Linux. Before the
change neither the Android default nor the forced choice attached.

All four original registrations, including their six exact Flutter
platform variants, and 63 focused native tests passed.

## CustomScrollView

The custom view follows the same mobile, desktop and forced
selection rules, and both CustomScrollView and ListView default
to an unset request. The default and forced cases and all six
platform variants passed on pinned Flutter.

That selection also applies to the slivers themselves. A retained
CustomScrollView now constructs its slivers against the selected
controller and the effective direction, caching that delegate for
stable frames. The native horizontal RTL probe verifies that the
sliver receives the primary controller and reversed direction;
the 400px range is published on that controller, not the local
fallback. Raw Viewport still keeps explicit position ownership.

Five original registrations and 44 focused native tests passed.
The broader list suite retained its same 31 failures.


## Default drag physics

The ScrollView constructor declares always-scrollable physics for
an explicit primary view or an implicit vertical view without a
controller. That declaration is independent of whether the view
actually inherits a primary position. Explicit physics overrides
the constructor default. The shared rule applies in ListView,
GridView and CustomScrollView, not in the lower-level Viewport.
The default changes drag eligibility without replacing the ambient
boundary policy (clamping or bouncing).

All eight original registrations passed on the pinned reference:
four constructor checks and four real drags of an empty ListView.
The native drag at (100, 100) to (100, 200) now produces an overscroll
notification only when allowed, with zero min/max extents, zero
pixels and a negative overscroll amount. Previously the explicit
primary list unexpectedly ignored the drag. The constructor test
also checks explicit-controller and explicit-physics precedence.

The four focused targets passed 80 tests. The broader list target
passed 69 tests and retained exactly the same 31 older failures.


## Explicit position precedence

ListView, GridView and CustomScrollView attach an explicit controller
without attaching the surrounding primary controller, on both axes.
The six original registrations and native mounted counterparts passed.
A native control without explicit controllers independently checks that
a horizontal view does not inherit a scope configured for the vertical
axis. The primary-controller and directional-focus targets passed
all 25 tests.


## Route keyboard actions

Flutter supplies an independent, retained primary controller for each
modal route. A navigator-shaped Incular WidgetsApp now supplies one per
mounted route entry instead of leaving the controller absent. Before
the change, both native keyboard cases failed on that missing scope.

The original one-position registration passed on both implementations:
in the 800 × 600 scene, Page Down changes the position from 0 to 400
and moves the first 800 × 50 box to y = -400. Page Up restores the
position and the same box's bounds. A separate authored probe passed
on both when keyboard focus was on a sibling outside the scroll view,
which exercises lookup through the route scope rather than an ancestor
scrollable. Native named-route coverage confirms that a pushed route
gets a different position and popping it returns to the old offset.

The pinned two-position diagnostic (`scroll_view_test.dart:1655`) is a
paired mismatch. Flutter mounts both 400 px wide primary sliver views
and rejects Page Down only when the route fallback action is ambiguous.
The native fixture mounts the first with the same 400 × 50 row geometry
and 0–400 px range, then tries to mount a second primary sibling.
Incular rejects the second during layout with `DuplicateScrollAttachment`
and leaves the first viewport's geometry and metrics unchanged. The
single-writer guarantee prevents arbitrarily moving one sibling but
does not implement Flutter's independently attached positions.

The focused rerun covered the mounted primary actions and scroll
intents (12 passed).

All 31 focused native cases passed across six runtime targets.
