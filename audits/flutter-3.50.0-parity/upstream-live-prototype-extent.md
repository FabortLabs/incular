# Prototype extent and intrinsic reorder rows

Pinned Flutter `widgets/reorderable_list_test.dart:1402,1444,2000`
was run against 3.50.0 on Linux. Native mounts compare the original
constraint behavior: fixed and explicitly sized prototype values of 30
override three different requested text heights. A small drag starting on
the first of five 100-pixel rows leaves the second at y=100 with intrinsic,
prototype, and explicit fixed extents.

The authored reference also mounts a real layout-dependent prototype
in a ListView, a SliverPrototypeExtentList, a ReorderableList, and a
SliverReorderableList. It receives a tight cross-axis constraint and a
loose main-axis constraint. When the viewport width changes from 200 to
320, the prototype changes the row extent from 50 to 80, and the row
bounds and maximum scroll position update. Before the fix all four
native lists used a 48-pixel estimate as the final row height.

Incular now retains the actual measurement-only prototype, not a guessed
extent substituted for the widget. The prototype contributes neither paint,
hits, semantics, nor scroll anchors, and the mounted regressions check
that only rows paint and respond to taps. An undecorated reorderable
row likewise receives natural main-axis constraints and reports its actual
height; its estimate is only used to locate the provisional cache window.
A declared constant extent uses the fixed-extent index and does not build
a per-row measurement table.
