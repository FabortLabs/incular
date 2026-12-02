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
