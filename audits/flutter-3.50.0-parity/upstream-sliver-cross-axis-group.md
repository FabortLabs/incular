# Flutter 3.50.0: SliverCrossAxisGroup

## Plain, weighted, and capped lanes

Compared the original registrations in
`widgets/sliver_cross_axis_group_test.dart`: :19, :84, :182, :240,
:302, :367, and :537. All seven ran on the pinned Flutter checkout.
Native tests use the public variable-extent SliverList with actual
20-child delegates. The vertical lanes use widths of 30/180/90
and the horizontal lanes use 30/380/190. Reverse scrolling reverses
the main axis, not lane order. Other retained scenes verify 3:2
weights, equal weights, and a 200 px cap reduced to 100 px because
the preceding fixed lane used the first 200 px.

In all these cases the longest lane gives a 6000 px scroll extent.
The unweighted case starts with two visible rows in the first lane
and three in the second. Jumping to 5400 shows the final two rows in
the first lane and none in the shorter lane. The native viewport checks
actual clipped bounds, not the presence of rows in its offscreen cache.

Before the fix, plain SliverList reported 5496 px in the mixed scene,
using a 48 px default for the unmeasured tail. An early measurement
pass also clipped the 5400 jump to 4896. Plain SliverList now projects
the tail from the current measured child sample, carrying that estimate
provisionally across a compatible rebuild. The same chunked index
continues to provide positioned lookups; explicit Incular ListView item
extent estimates retain their separate behavior. Arbitrary distant seeks
with an unmeasured, nonuniform prefix are not established by this probe.

29 focused native tests passed across the group, sliver delegates, padding
corrections, neighboring sliver behavior, and centered viewports.

## Pins and physical transforms

Paired :673 (local origins transform to (0, 0) and (150, 0)),
:691 (60 px pin pushed back by 20 px at scroll 560), and :749
(40 px collapsed pin pushed back 10 px at 570, but not at 550).
The original registrations passed on pinned Flutter. Native
uses real persistent-header delegates and retained child geometry.

An authored pinned reference establishes that the reverse-axis
parent offset is physical, not a mirrored logical offset. At scroll
570 the 40 px header starts at y=560, at scroll 550 it starts at
y=550. Two side-by-side pinned headers share y=0 at scroll 200
rather than stacking. At scroll 580 their top coordinates are
−40 and −20, so both end exactly at the group's last 20 px.

The viewport keeps using the geometry of the longest lane, while
the group independently offsets each lane and its pin before painting.
29 focused native tests and the two authored Flutter controls passed.
Other floating-header gesture and paint-visibility cases remain separate.

## Hit testing and pointer coordinates

Paired :459 and :1059. Rebuilding switches a tap handler from lane 0
row 0 to lane 1 row 2. Real down/up dispatch reaches each new target
and does not call the removed handler. A separate 20 × 40 fixture
taps both lanes at four positions on each axis. All eight callbacks
receive the same local and global coordinates as Flutter.

The coordinate fixture originally received no callbacks. When a
scrollable's drag recognizer was also present, a quick tap reached
release before the press deadline; Incular then rejected a detector
that used only onTapDown. The release now checks the same set of
tap callbacks as enrollment. Tests ran against the original Flutter
registrations and the native retained tree and recognizer.

## Focused editor retention

An authored pinned probe places a real EditableText in a fixed-extent
lane, both directly and beneath SliverConstrainedCrossAxis. At offset
1200 the field remains mounted and focused, but is no longer a hit
target. When it loses focus it is allowed to leave the cache. Scrolling
back mounts a new editor with the same controller text. Both Flutter
controls and the matching native scenarios passed.

Incular previously dropped the active text-input client on the first
jump. The group now forwards the focus keep-alive request using the
individual lane's child ID. This is an authored regression, not an
additional upstream registration.

## Floating headers during touch and programmatic scrolling

Paired :718, :782, :821, :864, and :981. Three real upward-scroll
gesture traces start at offset 600 and record inner sliver paint extent
and retained box bounds after each touch move. An ordinary floating
header shows 40 px after a 40 px move, and a variable header shows
30 then 50 px. A pin with a 40 px minimum must stay at 40 px after
the first 30 px movement and clear its −10 px parent correction on
the next move, growing to 50 px. Incular previously expanded it all
the way to 60 px on that first move. Programmatic jumps do not reveal
either ordinary scrolling or floating headers.

Delegate-backed persistent headers now track the full extent before
floating back into view. The separate Incular resizing-header behavior
is unchanged. The cross-axis and obstruction targets passed. Two
pre-existing no-rebuild failures found in adjacent tests were corrected
separately by updating only the retained accessibility tag, without
rebuilding the header subtree.

Pinned :896 and :937 also pair. A real 10 px touch move from
offset 600 exposes 10 px of the ordinary floating header, or leaves
the 30 px pinned minimum shifted up 20 px. In both cases the painted
region ends at y=10, and lifting the finger keeps the same geometry
and offset because snap is disabled. All three focused native
floating-header cases passed.

## Exhausted lanes and the exact paint boundary

Four unchanged registrations passed: `sliver_cross_axis_group_test.dart`
:428, :588, :628 and :1013.

- **428:** Flutter reports a missing direct cross-axis group owner when
  applying the expanded descriptor. The Incular baseline produced no
  diagnostic. The normal sliver factory now reports the same parent
  requirement in debug builds. A keyed descriptor used directly in a
  group remains transparent and preserves the 2:1 lane widths. An
  intermediate padding render does not pass its group's permission to
  the nested descriptor. Release rendering is unchanged. The unchanged
  pinned original and 45 focused native group tests passed.
- **588 and 628:** fixed lanes run before flex lanes. Neither native
  failure was reported in the baseline. A positive-width group that
  consumes its entire width before another fixed or flexible lane now
  emits the same diagnostic and stops that invalid group layout. The
  diagnostic is once per invalid episode. Widening from 300 to 350
  restores the flex lane at x=300 with width 50; narrowing again reports
  once more. A fully zero-width host remains supported without a
  diagnostic. Release behavior is unchanged.
- **1013:** at offset 0 the four native lanes of heights 1000, 400,
  500 and 300 paint in order. At offset 400 the published display list
  includes only the 1000 and 500 lanes; a lane that ends exactly at
  the viewport start does not paint. Flutter invokes both visible
  painters again. The native retained renderer reuses both recordings,
  so no application painter is called again in this frame.

All 22 focused native tests passed. The neighboring constrained adapter
fixture now checks measured and published geometry without assuming that
feeding back its already-known explicit height must change state.

### Unknown lane extent before a footer

An authored Flutter probe uses a parallel group with a 160 px fixed
lane and a nullable one-column grid. The grid eventually has eight
40 px rows. A 30 px footer follows the group in a 100 px viewport
with caching disabled. The initial range is open, and only the first
three grid indices are built. At offset 225 the grid finds its end
and the maximum becomes 250. The last grid row starts at (100, 55),
and the footer moves into view at (0, 95), then to (0, 70) at the end.

Incular originally published its internal 171,796,070,000 px estimate
as a real maximum. The group correctly reported the unknown lane,
but the viewport only honored that flag when it had a single sliver.
The viewport now checks the entire forward growth run. The finite
sibling and footer don't close the range prematurely. An off-window
retained footer also no longer counts as cache coverage for an earlier
visible gap, so the jump lays out the missing rows. The internal seek
estimate and builder policy are unchanged. This probe is authored and
doesn't add an upstream registration.

A one-pixel native scroll inside the already materialized window invokes
no builder and adds no layouts. The pinned probe and 36 distinct focused
native checks passed, including cache geometry and centered viewports.

### Expanded lane flex must be positive

The authored pinned constructor probe rejects zero and negative flex
and preserves positive weights of one and two. The native flex type is
unsigned, but both the direct constructor and typed builder previously
silently treated zero as one. Both now diagnose zero in debug builds.
Positive weights and the release fallback are unchanged. This authored
check does not add an original registration.

### Constrained lanes diagnose invalid width limits

The authored pinned probe rejects negative, negative-infinite and NaN
limits in the render constructor. Mounted zero, 125 px and positive
infinity limits in an 800 px viewport produce widths 0, 125 and 800 px,
each with the same 18 px main-axis height.

Both native descriptor constructors formerly erased invalid values before
the render could diagnose them. The lowering path now reports invalid
limits in debug builds and keeps the existing safe zero-width fallback.
The valid mounted widths match, including zero and positive infinity.
Both pinned probe cases and 20 focused native tests passed. These are
supplementary cases, not additional original registrations.
