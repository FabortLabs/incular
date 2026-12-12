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

## ListView prototype laziness and visible rows

Two original Flutter cases at `widgets/list_view_builder_test.dart:286`
and `widgets/scroll_view_test.dart:1730` passed on the pinned reference
and in the native tree. A 300px prototype builds exactly [0, 1, 2]
at offset zero and [27, 28, 29] on the jump to 8,400px. Only 0–1
and 28–29 respectively occupy pixels in the viewport. A row
touching an edge without positive overlap is not visible.

The other mount requests case-specific heights 20, 30, and 40,
but its prototype makes all three rows 30px. All three remain
individually hit-testable; the retained prototype is measured but
does not paint. This replaces an older control's assumption that
there are only three retained elements, which incorrectly counted
the measurement-only prototype as a list row.
