# Grouped sliver geometry and first-frame painting

The pinned group combines two 20-item lazy lists at 300px and
200px respectively. The focused tests use the same viewport
(300×600), directions, and jumps, and inspect the real child
constraints, list and group geometry, retained bounds, and emitted
paint coordinates. The simple adapter case also checks that the
second box paints immediately after the first in window coordinates.

The first native run exposed two independent problems:

- Both horizontal jumps to 5700px clamped at 4896px. In vertical
  mode the last row of the first list landed 252px away from its
  expected view edge. The native scroll extent used measured samples
  to estimate the list, but physical seeks still assigned 48px to
  unknown rows.
- Reverse layout knew where the rows belonged, but its first paint
  could be empty. Layout published the content length after the
  compositor had calculated the translation for an empty viewport.

For variable lists within a group, uniformly measured leading
rows now supply the initial provisional extent. Exact measurements
remain authoritative, and mixed leading samples do not change the
established estimate. The shared extent index stores measured pixel
totals separately from unmeasured counts, so changing the estimate
does not walk or rebuild the row index. Seeking remains logarithmic
in the number of chunks. Standalone viewport anchor policy is not
changed by the group configuration.

Sliver layout also updates the content layer after publishing the
final metrics, without waiting for a second compositor tick or
discarding an active overscroll stretch. The tests require the
correct painted rectangle on the first frame in all four directions.

This does not establish exact seeking for arbitrary unseen row heights.

All five named pinned cases and their mounted native counterparts
passed. The viewport direction controls, sliver-list controls, and
extent-index test passed. Two wider targeted scroll targets had the
same 45 failures on both the previously published master and the
revised code; no new failing case was introduced. Those failures
remain open rather than being counted as parity or masked.


## Lazy builds, visibility, and hit testing

The original layout described the visible bounds but invoked all
four adapter painters. The group now keeps invisible members
measured without painting them. A cached child that crosses into
the visible window refreshes its placement instead of relying on
the unchanged cache coverage. Painter callbacks are [0] initially
and [1, 2] after a 1,000px jump, matching the respective Flutter
counts of one and two.

A grouped list builds its first row to learn the extent before
expanding its initial cache window. The first group builds 17 rows
and reports an 850px cache extent; each of the two offscreen
groups builds one measurement-only row. The old counts were
[18, 0, 0].

Tapping the first collection reaches its first tile. Replacing its
descriptor and jumping 6,000px still reaches tile 2 in the second
collection, rather than clamping to 2,640px. Compatible grouped
lists carry the provisional coordinate scale while freshly mounted
rows are verified. Scoped child IDs route provisional extent
invalidation through the nested group, without conflating sibling
lists.

The accessibility tree visits the 300px, 500px, and 400px members
in collection order after scrolling past the earlier member's
cache boundary. Through a 500px pinned header, the list still
receives cache origin -250 and remaining cache extent 1,100.

All five additional exact Flutter registrations and their mounted
native counterparts passed. Decoration and padding-hit controls
also passed. The one failure in the separate sliver semantics
target, `the_sliver_node_holds_its_children_only`, also reproduces
on the previously published master.

## Pinned headers and centered groups

A pinned child inside a group had its scroll offset applied in the
group and again by the containing viewport. At scroll 620, a
60px header painted at y=620 instead of y=-20. The group now resolves
pinning in its own coordinate space, corrects overhang at its
trailing boundary, and sends the resolved overlay position to the
outer viewport. The child's reported paint extent is still 60px;
only 40px of its group-visible footprint remains.

The variable 40–60px header reports 40px and paints at y=-10
when 30px remain, and at y=0 when 50px remain. Multiple headers
stack in all four scroll directions. Forward and reversed groups
use the same logical correction, mirrored by the viewport.

Before a viewport's center, a main-axis group lays out its
children from last to first in the growth direction. The negative
51px jump now leaves the four adapter tops at -49, 1, 51 and 101px.
Adjacent groups retain the expected 10px changes in the trailing
row's physical position, even when a pinned header overlaps it.

The nested fixture also verifies all four header positions at four
scroll offsets in both vertical directions. Six pinned originals
and all 15 native group tests passed. The older targeted suites
have the same known failures. Three floating-header registrations
and the reveal-after-pinning registration passed on Flutter; their
native pairing remains open in this batch.

## Floating and reveal

Real touch input reveals a fixed floating header and variable-height
floating and floating-pinned headers within their own group's bounds.
The probes verify both sliver paint extents and the visible painted
rectangles during the reversed drag, including the negative child
offset while a header is only partially revealed.

Showing a target inside a group now reserves its preceding pinned
header's space. At the reveal position the target starts at y=50,
not y=0 behind the header. The group still contributes no header
obstruction to its siblings in the outer sequence.

Four exact Flutter registrations and the native tests passed. The
remaining failure in the separate sliver semantics target was the
same pre-existing child attachment case noted above.

## Pointer and reveal coordinates

The 30px viewport and two 20px children report the same child
index, local coordinates, and unchanged global coordinates on all
12 touch taps, with both scroll directions before and after the
10px jump. In reverse, x=0 at y=10 misses the 50px gesture region
while y=69 hits it. The reversed 20px adapter's local origin maps
to (0, 310) in both layout bounds and local-to-global coordinates.

Default ensure-visible moves an offscreen 100px adapter to (0, 0).
At 4,320px deep in three nested 60-row groups, a tap routed to the
first 72px row in group two resolves that same row; explicitly
requesting its reveal leaves the scroll offset unchanged. This
pairs the exact Flutter regression, whose fixture uses tap and
ensureVisible, not an actual text input.

All five original Flutter widgets cases passed. All 22 native group
tests passed on the published implementation without another fix.

## Offscreen accessibility and fractional geometry

An adapter that starts exactly at the end of the 300px viewport
remains mounted and has one accessibility node, but Incular emits
no paint command for it. An adapter farther away than the cache
extent loses its label from the accessibility tree unless wrapped
with SliverEnsureSemantics; with the wrapper it has one node and
still emits no paint. This distinguishes mounting, paint, and
accessibility instead of requiring all three to have the same
visibility.

The pinned-header precision regression also passes with six
alternating 70px children, a 201px viewport, and the closest
native f32 offset to Flutter's 60.22678428085297. The offset stays
stable, layout extent stays nonnegative and below paint extent,
and each finite paint extent fits the remaining space.

Four original Flutter registrations and all 25 native group tests
passed. The variable-height list rebuild registration also passed
on Flutter; it is not credited here without a native counterpart.

## Snapping after touch release

A non-floating header remains unpainted at offset 630 in the
660px group and correctly reports zero layout extent.

A 10px reverse touch drag produces 10px paint extent for a
floating header and 30px for a floating-pinned header without
starting the animation while held. On release, both animate to
a 60px extent at y=-50, leaving only the last 10px of their
group painted without changing the 650px scroll offset. Before
the fix the floating delegate animated to zero rather than 60px.

The persistent delegate now observes the last real user direction
at the end of scrolling, as in Flutter's
`RenderSliverFloatingPersistentHeader.maybeStartSnapAnimation`.
The existing midpoint policy remains for the non-delegate
headers outside the nested-scroll path.

The three original Flutter registrations and all 61 focused native
tests passed, including the snap, cross-axis, and sliver-fix controls.

## Retaining position when list rows fill in

The final original group scenario starts with 30 rows alternating
between 96px and zero. At offset 750, replacing all empty rows with
96px rows retains the anchor and shows rows 12–19. Two reverse
drags show rows 10–16 at offset 500 and rows 7–13 at offset 346.
Returning to the beginning shows only rows 0–6 at offset zero,
with a 2,280px maximum.

Before the fix the first reverse drag already showed rows 7–13
instead of 10–16. The grouped list now retains the first cached
row's origin across a compatible rebuild. When an earlier measured
row would prepend before logical zero, its correction moves both
the content origin and the viewport by the same amount. A nonzero
origin bias temporarily requires scroll layout even if everything
visible is still in the cache; otherwise rows before the stale
origin could remain unreachable.

All 33 original SliverMainAxisGroup registrations now have paired
native evidence. The 28 native group tests passed. The other three
focused targets reproduced the same 46 pre-existing failures and
no new ones.
