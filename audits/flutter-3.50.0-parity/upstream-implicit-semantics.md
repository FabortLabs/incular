# Implicit container semantics

The two pinned `widgets/implicit_semantics_test.dart:11,153` originals
pass. The paired native fixtures also use mounted updates:

- The plain container absorbs the two compatible labels in reading order.
  Setting explicitChildNodes exposes them separately. Inserting the
  "Signed in as" annotation then produces one combined child label;
  turning explicitChildNodes off absorbs the entire label into the
  original container. The container keeps its ID across all four steps,
  and stale child IDs do not remain in the graph.
- Three selected annotations conflict even though their selected values
  are all true. Each retains its own label, LTR direction, selected flag,
  and place in the child list.

The label policy preserves the existing independent hint/value
composition. A direct BlockSemantics still owns the rule for hiding
earlier siblings; introducing the stable annotation wrapper cannot
put that boundary below a new scope.
