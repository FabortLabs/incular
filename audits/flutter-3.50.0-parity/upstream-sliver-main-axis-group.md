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
