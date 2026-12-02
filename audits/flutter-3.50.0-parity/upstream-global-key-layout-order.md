# GlobalKey updates across a deferred layout build

Four original registrations passed in `widgets/framework_test.dart`:
the early layout-builder move backward (:149), move forward (:224),
single-global-key move (:306), and keyed PageView reattachment (:1149).

The native fixture dirties the retained second child with its setter,
replaces the parent LayoutBuilder before the next layout, and records
the actual build order. The old closure never runs. Each observed new
position builds once with the correct child; global identities and
render objects follow their children in both directions, and final
origins follow the new row order. The third case verifies behavior
when only the moving child uses a global key.

In the page case a 300ms easing animation reaches page one. Replacing the
controller and removing the second page returns to page zero, detaches the
old controller, and leaves only the first actual keyed page mounted. The
original uses GlobalObjectKey strings; the native lifecycle comparison uses
existing stable GlobalKey tokens. Object identity constructors are audited
separately. Seventeen focused native checks passed.

## Valid moves inside and out of layout builders

All three unchanged `layout_builder_and_global_keys_test.dart` cases
(:39, :62, :103) passed. The first materializes a box LayoutBuilder,
marks the actual retained StatefulBuilder dirty from inside the new
layout callback, and moves its GlobalKey out of its wrapper. The same
element, render object, and setter survive. The second moves a generated
key out of its old LayoutBuilder while changing the enclosing layout
direction from LTR to RTL, verifies the same retained identity, and reads
RTL from the actual new BuildContext. The third performs the stateful
move in a real SliverLayoutBuilder returning a SliverToBoxAdapter, with
the same scroll attachment. All three focused native checks passed and
the retained trees still satisfy ownership invariants.

## Cross-builder moves and a single leaf layout

All three exact `layout_builder_mutations_test.dart` references passed.
The :25 native fixture puts the original key under the later, additionally
wrapped LayoutBuilder and transfers it to the earlier one. The original
element and render slots survive, with precisely one registered key.

For :152, a retained leaf reads MediaQuery and counts actual custom-layout
invocations. A state update changes brightness from light to dark at the
same time as it tightens the leaf constraint from 20 to 10 inside the
LayoutBuilder. The count goes from exactly one to exactly two, not three.
All five focused native checks passed.

For :81, the pinned original moves [A, B, unkeyed] to [B, unkeyed, A]
between three real SliverLayoutBuilders. The native mounted equivalent uses
the same unequal padding and records the exact prefix extents 0, 6, 26,
46 before and after, with the same viewport attachment. An authored
equal-constraints case checks the nested builder caches: both forward
and backward handoffs retain the correct cached result, local keys do not
cross parent boundaries, and a key absent for a completed frame rebuilds
when it returns. Another mounted probe releases a key, corrects the scroll
offset by one pixel before reaching the new slot, and claims the same cached
result on the retry. The exact :81 original and all 18 focused native
sliver-builder tests passed.

The handoff is for compatible retained render state among sibling raw
sliver builders in one sequence. It is not an assertion that Incular
has Flutter's globally addressable SliverPadding element or that raw
render keys can move through unrelated wrapper trees.

## Replacing a nested sliver key

A custom pinned Flutter probe confirms that rebuilding with the same
nested SliverLayoutBuilder key keeps the same render object and cached
callback result, while replacing the key recreates both. The native
test reproduced an unwanted cache transfer on the key change, then the
fix made adoption conditional on compatible nested keys. It preserves
the viewport attachment, the size of the real child, and the unchanged
key's cache. All 13 focused native sliver-builder checks passed at the
time. This narrower custom comparison does not increment the upstream
count; the cross-builder case is compared separately above.

## Direct keyed sliver reordering

A custom pinned Flutter test reorders two direct GlobalKey slivers
under unchanged constraints. Both render objects and their cached
callback results survive. Before the native fix, both callbacks
reran because retained state transferred by position. State adoption
now uses the unique direct sliver keys and will not transfer from a
different key or ambiguous duplicate; wholly unkeyed viewports still
use the positional path. The native fixture retains both callbacks'
results, the original viewport attachment, and the zero offset.

Fourteen native sliver-builder checks and seven adjacent mounted-viewport
checks passed. A separate centered translucent-hit fixture also failed
at the prior commit, confirming that it is not a side effect of keyed
adoption. This custom reorder is separate from the original nested
cross-builder GlobalKey case and does not increment the upstream count.

## Dirty leaves inside moving global-keyed subtrees

The unchanged `widgets/global_keys_moving_test.dart:59` smoke test
passed. The native companion first marks only the first mounted leaf
dirty, pumps that build, then reverses the two unkeyed outer builders.
Both keyed containers and both keyed stateful leaves keep their mounted
identities; the leaves retain their render objects and swap their
complete layout rectangles. The original setter still rebuilds only its
own leaf after the move, and the tree's ownership invariants pass.
All five focused native tests passed.
