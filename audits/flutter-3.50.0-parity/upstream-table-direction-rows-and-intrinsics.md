# Table direction, row validation, and intrinsic widths

Pinned Flutter 3.50.0 `ab2912035e`; unchanged Incular production `c647cb85`.

Ten exact Table registrations passed on the pinned reference.
All rows have correct 100/110/125 fixed widths and Table width
335. LTR relative left coordinates match [0,100,210] (:136).
In ambient RTL (:194), Flutter uses [235,125,0]; Incular still
uses the LTR coordinates for every row. This is direction
handling, not a text width or operator precision issue.

Rust accepts an incomplete final row in its flat row-major
API. The original one-cell/empty-row test (:800) is partial.
The pinned authored fixture uses rows of width two and one,
which can be expressed as the exact same three cells in Rust,
and proves Flutter rejects those unequal rows. A complete
two-by-two Rust control succeeds. See
`flutter350_table_direction_and_rows` and
`table_incomplete_row_reference_test.dart`.

The explicit TableBorder smoke test (:252) and the missing
textBaseline default assertion (:787) are reference-only:
Rust lacks TableBorder and baseline-aligned table cells.
No surrogate clip or synthetic border was treated as parity.

Six/seven flex column small-deficit layouts (:310,:327)
pass without errors. Intrinsic sizing, resizing all cells
of a previously wide column, and switching from flex to
intrinsic (:391,:415,:452) match the original relative size
and equal-height checks. This is not a claim about identical
glyph widths between engines. See
`flutter350_table_intrinsics_parity`.

## Retained RTL column ordering

The pinned RTL case at `:194` now matches all three rows and their
fixed widths. Both frameworks also retain the same first cell on
an ambient LTR → RTL change, then honor an explicit LTR override.
Only horizontal positions change: the logical cell order and render
identities stay intact. An Incular layout control verifies spacing
and fixed columns under a wider tight parent. Context-free Incular
tables default to LTR; this does not match Flutter's separate debug
assertion when there is no ambient Directionality.

## Intrinsic row height and per-cell alignment

The pinned widget `:923` and rendering `:379` originals match. Cells
with IntrinsicHeight contribute their natural heights and are then laid
out to each row's tallest cell, not to the overall table height. The
RTL 300×300 rendering case keeps 200px-high cells at x=150 and x=0.

The authored RTL comparison switches a retained cell from Fill to
IntrinsicHeight. Fill yields a 40px row from the other cells; with
IntrinsicHeight its natural 100px height grows the row and moves the
10px bottom-aligned neighbor from y=30 to y=90. An all-Fill row is zero
height. Per-cell overrides work independently of the table default.
Text-baseline alignment remains separate.

## Explicit rows

The pinned :800 test and the separate two-cell/one-cell authored
control pass. The Rust port now supplies explicit TableRow values to
Table::from_rows. A one-cell row followed by an explicitly empty row
returns the matching irregular-row error, and a partly filled second
row also fails. The error carries the first offending row and exact
counts. Equal rows preserve the cell order and render geometry; empty
and all-empty input make an empty table. The original flat constructor
intentionally still supports incomplete final rows and is tested
separately. Row metadata such as keys and decorations is not compared
by this check.

## Composite column-width policies

Pinned `rendering/table_test.dart:345` and `:362` pass. Native minimum
and maximum policies preserve a single real flex weight with either
operand order; two flexible operands take the corresponding min/max.
The policies can nest without losing either operand's intrinsic width.
Rust width policies are now cloneable rather than copyable because
the new composite variants own shared immutable operands.

The pinned authored `table_composite_widths_test.dart` and retained
native replay also agree on five exact layouts. At width 160, the
maximum of a 100 px fixed width and flex keeps its 100 px floor and
leaves 60 px to the other cell. A minimum of fixed 100 and flex still
expands to 150 px in a 300 px two-flex table; the minimum applies to
intrinsics, not as a hard cap on flex. The native replay preserves the
same two keyed cells and produces no visible border without an explicit
border. Ten pure-layout and 31 retained layout, intrinsic, direction
and border tests passed. Independent cell min/max measurement for text
is the next comparison; these fixtures use fixed or empty cells.

## Independent minimum and maximum content sizing

The pinned authored `table_intrinsic_column_shrink_test.dart` mounts a
letter-wrapped cell and a 40 px fixed column. Both actual tables report
minimum and maximum intrinsic widths of 96 and 166. At a tight width
of 120, the text cell shrinks from its 126 px ideal to 80 px and lays out
two 14 px lines. At width 80, it stops at its 56 px intrinsic floor, so
the second cell begins at 56 and naturally extends beyond the 80 px
table. At width 180, the two columns grow equally to 133 and 47.
Both height queries and live geometry agree at all four widths.

The retained solver now uses both dry bounds when the cell supports
them, and keeps its earlier live sizing fallback for layout-only
builders. It exposes real table min/max queries, with no layout of the
children required for a dry query. Existing width composition, row
direction, intrinsic heights, and border tests passed (49 widget and 10
pure-layout checks). This authored comparison does not increase the
original-registration count.

## Baseline-aligned rows

Pinned `widgets/table_test.dart:787` rejects a baseline alignment
without an explicit text baseline. The native table now rejects the
same invalid configuration before mounting its children. Alphabetic
baseline layout uses actual child metrics, combining the greatest
distance above and below the baseline to size the row.

The pinned authored `table_baseline_alignment_test.dart` and native
replay have the same two real baseline cell offsets (0, 8) and (40, 0).
The first row ends at y=25 and the table reports baseline 20 and total
size 120×37. Flutter places its third, baseline-aligned cell with no
real baseline at the common baseline (80, 20), not the row top;
Incular matches the measured result. A parent Baseline widget in the
Flutter probe independently observes the table's exported baseline.
Twenty-eight focused widget tests and ten pure layout tests passed.

## Empty explicit rows

Pinned :882 and the mounted Incular test both accept a row with one text
cell and reject a table made from a row with no children. The native
error names the missing cell and its message matches the original. An
all-empty explicit list also fails. A list with zero rows remains valid,
and mixed lengths still use the irregular-row error before the empty-row
check. The flat ragged-tail extension is unchanged. The pinned original
and all eight focused native table tests passed.

## Default text cells, nested render depth, and sparse sizing

The pinned widget originals :51 and :79 passed. The mounted native
three-by-three table has equal render sizes for the same cells in
both text directions, with no border or stroke commands. The nested
table is a direct render child of the outer table and the text is a
direct render child of the inner table. The topology invariants hold
with no row wrapper inserted between them.

Pinned `rendering/table_test.dart:63` passed unchanged. The native
`Table::sparse` fixture now mounts only the occupied coordinates:
zero children initially, then one, then four. With the same
intrinsic columns and baseline defaults it measures 0 × 0, 100 × 200
and 130 × 230, ending at (335, 185). The four occupied child origins
and sizes match exactly, including the cell with a requested width
of 30 that is laid out at 100. Removing the three earlier cells restores
100 × 200 without remounting the remaining cell. Dry width and height
agree with the final 130 × 230 grid, and the default paints no strokes.

This is a paired mismatch for diagnostics only. Flutter labels each
physical coordinate and prints its null slots and complete offset arrays.
Incular reports the configured five-by-five grid and the actual mounted
count, naming its four occupied coordinates in the diagnostic tree,
without enumerating nulls or printing Flutter's offset arrays.

Additional native cases exercise invalid dimensions and coordinates,
explicit-key movement when only a coordinate changes, RTL with a vacant
fixed-width column and blank spaced rows, and retained accessibility
row/cell IDs when filling then emptying an interior slot. The focused
widget, inspector and memory checks passed with DevTools enabled
(84 cases), as did the two adjacent layout-crate checks.
