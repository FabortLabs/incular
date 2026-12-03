# Table row retention, accessibility and LayoutBuilder baseline

Pinned Flutter 3.50.0 `ab2912035e`; unchanged Incular production `c647cb85`.

Five more original Table registrations passed on Flutter.
An empty table (:47) and repumping unchanged flex columns
with different labels (:357) match. Changing 3×3 to 4×2
(:274) preserves the first render identity on both. Rust's
flat slot 6 wrongly reuses the old third-row render for a new
second-row cell. Flutter treats the old row as removed.
The old flat constructor could not represent a TableRow with no children.
The newer explicit-row API now [pairs :882](upstream-table-direction-rows-and-intrinsics.md#empty-explicit-rows).

In the original structural accessibility case (:967), Flutter
groups the two named leaves as Table → Row → Cell. Incular's
real semantics tree contains both labels but only two Text
nodes, without table roles. This is partial against Flutter
host/direction wrappers, not a native assistive-technology
delivery check. See `flutter350_table_retention_semantics`.

The original LayoutBuilder case (baseline_test.dart:97) passes
on Flutter. A separately verified fixture compares actual text
directly and through LayoutBuilder and repeats both with a
no-baseline box. On Rust the direct text top is 98.86929
relative to the outer box, computed using the real reported
baseline 81.13069. With LayoutBuilder it becomes 80 although
the leaf retains its baseline. Both no-baseline controls
correctly use 80. The original custom RenderBox's reading is
not directly representable in this Rust test, so the
original is partial. See `flutter350_layoutbuilder_baseline_parity`
and `layoutbuilder_child_baseline_reference_test.dart`.

## LayoutBuilder baseline repair

LayoutBuilder now forwards the generated child's actual baseline and
clears the value when the child has none. Flutter's original at line 97
was rerun; the focused Incular port uses a real Baseline widget to report
the same 20 px metric in place of Flutter's test-only render detector.
Both place the generated child at 160 px relative to the surrounding
baseline's origin. Additional tests verify text metrics, the bottom-edge
fallback, and replacement of the retained generated child across
20 px → absent → 30 px. All four LayoutBuilder and both Stack baseline
checks pass.

## Row-aware column-count changes

The pinned `:274` original and native port now agree. Reconciliation
matches each row separately instead of letting old flat indices decide
which cells survive. An authored comparison also checks all surviving
cell identities in 3×3 → 4×2 → 2×4 transitions and confirms that newly
inserted columns and rows do not inherit state from removed cells.
The flat Table API still permits a short final row; explicit Flutter
TableRow keys, empty rows, and table accessibility roles are separate.

## Retained table accessibility

Three named Flutter originals pass: `:967` exposes Table → Row →
labeled Cell; `:1026` tolerates a cell descendant painting past the
row bottom; `:1068` keeps the same cell wrapper when the real editor
takes focus. The native ports exercise these same assertions. The
native graph tests also verify that zero-width cells and removed or
disabled tables leave no unreachable semantic nodes. An authored
Flutter comparison and native port move explicit cells from LTR to RTL
and preserve the row and cell node IDs.

The AccessKit consumer independently validates the table, row, cell,
and column-header role mapping. This does not assert native reader
announcements, synthetic row scroll actions, or the Flutter shell's
generic wrapper nodes.

## Row reveal after a retained layout change

An authored Flutter probe confirms an upstream cache issue: in a 120px
viewport, growing the first row from 50px to 100px moves the second
40px row down by 50px and preserves its semantic ID. Its retained
ShowOnScreen action leaves offset 0. A fresh Table at the same geometry
reveals the second row and reaches offset 20. Flutter registered the
closure against the first row rectangle.

Incular deliberately reveals the **current** bounds, reaching offset
20 for both the retained and fresh Table. The runtime test verifies
that the old synthetic ID cannot dispatch after removal. Existing
PageView reveal tests still pass. This authored comparison does not
alter the pinned original coverage count.

## RenderTable sizes and flat-cell updates

Pinned `rendering/table_test.dart:43,50,161,174,295` passed by exact name.
The native retained table shrinks to zero under loose constraints, divides
100 pixels among six actual cells, and detaches a removed last-row cell
before another layout. Two updates move the same three keyed cells
across the six slots without changing the table's own identity or its
two-row, three-column geometry. The tight 800×600 RTL fixture also uses
the original seven flex weights: 1 and six copies of 0.123. The measured
cells remain finite, retain their 100-pixel height, and meet edge to edge
without losing width. All five focused checks passed.

## Empty-table intrinsic dimensions

Pinned `rendering/table_test.dart:405` passes. The retained Incular
table has no cells and now reports zero for all four min/max intrinsic
width and height queries at both 100 px and infinity, before live
layout and after filling a tight 800×600 viewport. It still paints no
unsolicited border or cell. These queries previously returned no
intrinsic result for the empty table. All eight focused native table
tests passed.

The pinned :17 tight table also passes and the native size is exactly
800×600, but the original additionally asserts its detailed Flutter
render-tree diagnostic string. That case is partial; it is not counted
as a complete layout-and-diagnostics match.

## Render-object replacement before and after layout

Pinned `widgets/table_test.dart:753,824,854` passed. Native stateful
table cells independently switch from an empty box to the sole painted
and semantically exposed text, both with a parent repump and in the
last slot of a two-row, six-cell table without repumping the parent.
The live render kind and identity change for that last leaf only; its
five neighbors are retained. Another case replaces a mounted table
cell before its first layout, retires the old key, and paints exactly
one live replacement. Three focused runtime tests passed.

## Keyed row moves and cell ownership

Pinned `widgets/table_test.dart:490,538,596` passed. Explicit rows
now accept a table-local key. A moved row retains its unkeyed
stateful child and its original state setter, and removing the
first keyed row disposes just its own two cells. The other row
retains both live identities. A global-key cell moving from a
three-cell table to a separate subtree retains the same render
object while the original table keeps exactly two cells.

Native controls also move a global key into an earlier row of
the same table, allow equal local cell keys in distinct rows, and
reject duplicates within a row or among row keys. Explicit rows
have their own reconciliation scopes; otherwise their measured
geometry is unchanged relative to the flat constructor. The
flat constructor still supports a ragged tail. Nine runtime and
30 adjacent retained table, semantics and global-key cases passed.

## Row decoration retention and paint order

Pinned `widgets/table_test.dart:109` passed. The native decorated table
can reparent through another Center without replacing its table render
object or losing its row background. The authored pinned
`table_row_decoration_ownership_test.dart` and native replay also agree
on the exact colored rectangles behind the two rows, actual cell paint
on top, their new positions after reordering and reparenting, and no
stale red background once that decoration is removed.

A row uses the existing box decoration painter. Its background is
measured from the real table width and row height, but never participates
as a cell in the table's intrinsic widths, height, focus, pointer hit
testing or semantic row/cell counts. The native control compares the same
plain and decorated semantic table and sends a real tap to the cell.
Nine runtime and 25 adjacent retained row, semantics and border tests
passed. The exact fixture checks solid fills, not every BoxDecoration
option or the separate ShapeDecoration type.

## Tight empty-table diagnostics

The unchanged `rendering/table_test.dart:17` passed again. Incular
reports the same 800 × 600 tight allocation, zero layout columns,
rows and cells, and default flex column policy of 1. It also exposes
the descriptor's default configured column separately so it is not
mistaken for a visible cell. No border, placeholder cell or paint
command is emitted.

The control mounts two real rows and adds a decorative painter to
the first one. The inspector still reports two columns, two rows
and four cells with the retained 200 × 70 layout. The extra child
is not counted as table content. Native diagnostics are typed
properties, not Dart's textual dump, semantic boundary flag or
unknown/empty offset formatting. The original is a paired
diagnostic difference; all 23 focused native cases passed.
