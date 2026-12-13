# OverflowBar dimensions, placement and public controls

All nine named originals in widgets/overflow_bar_test.dart passed with the pinned Flutter 3.50.0 checkout. Incular widget-tree geometry uses keyed children of the same explicit dimensions. The focused Rust test target has three passing controls and four intentional mismatches.

| Registration | Result |
| --- | --- |
| :9 defaults | Reference only for the direct property assertions. The corresponding Rust builder defaults are private; alignment, overflow direction and explicit text-direction controls do not exist on the descriptor. Empty children and spacing are exercised in the behavior tests below. |
| :19 empty | Matches: tight 16x24 remains 16x24; loose constraints yield 0x0. |
| :46 horizontal | RTL mirroring and 0/10 gaps match for all four samples. The 48- and 32-high children stay top-aligned at y=0 instead of centered at y=8 and y=16 alongside the 64-high child. |
| :102 vertical | Partial mismatch for all six public downward configurations. At max width 100 Flutter uses one child per row and start/end/center horizontally; Incular puts the last two children in one horizontal run. At LTR start and zero gap the third child is at (64,48) instead of (0,112). Incular has no upward overflow direction setter, so the two reversed cases remain reference-only within this registration. |
| :205 width | At available widths 800/150 Flutter reports 152/150; Incular reports 152/152. Reproduced through the translated widget composition and with a direct finite root constraint, ruling out the sizing wrapper as the only cause. |
| :236 height | At available widths 800/150 Flutter reports 75/166; Incular reports 75/133 in both Rust harnesses. The latter is the height of two runs with an 8px gap rather than three vertically stacked children with two gaps. |
| :267 wider than intrinsic | Matches 800x600 and x origins [0,60,130] (LTR) / [750,680,600] (RTL). |
| :303 explicit row alignment | Reference only; OverflowBar has no public main-axis alignment setter for the six Flutter Row comparisons. Replacing it with a Wrap/Row would not test the public descriptor. |
| :365 zero area | Matches with nonempty text children: no crash and 0x0. |

Source trace: the Rust OverflowBar converts to a horizontal Wrap and maps overflow alignment to per-run cross-axis alignment. The Rust fixtures use only the OverflowBar API. Run "cargo test --locked -p incular-widgets --test flutter350_overflow_bar_parity -- --nocapture".

## Current retained implementation

The table above records the original Wrap substitution, not current behavior.
All nine original Flutter registrations passed again in the pinned SDK.
All twelve native cases passed in `flutter350_overflow_bar_parity`, including
the original matrix and the three additional cases below.

| Registration | Verified now on Incular |
| --- | --- |
| :9, :19 | The builder and constructor agree on defaults; absent alignment shrink-wraps, start honors ambient direction, downward order is the default, and the empty bar uses the smallest constraints. |
| :46, :102 | A fitting row vertically centers the children in both directions. An overflowing row becomes a single column in all eight original start/end/center, LTR/RTL and up/down configurations. |
| :205, :236 | The `IntrinsicWidth` and `IntrinsicHeight` compositions reproduce width 152/150 and height 75/166. This does not establish generic Dart dry-layout or intrinsic API parity. |
| :267, :303 | A wider tight parent keeps the default attached to logical start; explicit alignment fills the width and matches the corresponding Row's child edges in both directions. |
| :365 | Text children at zero width and height still lay out without error. |

The additional pinned `overflow_bar_boundary_test.dart` passes three
counterparts: at width 150 it is still a row, at 149 it becomes an upward
column without replacing children; explicit RTL wins over inherited LTR;
`IntrinsicWidth` ignores expanding row alignment during measurement; and a
single space-between child stays at logical start. Those three custom cases
do not add upstream registration counts.

The adjacent existing Wrap baseline-registration failure (`wrap_test.dart:878`)
reproduced unchanged. It is a separate audit item, not a failure of OverflowBar.

## Dry sizing at the exact wrap threshold

The authored pinned probe uses three children with total row width
164 px including spacing. A 164 px cap stays a 164 × 64 row; a
163.75 px cap produces a 163.75 × 150 column. Explicit alignment
fills the available width when there is room. An empty bar returns
the incoming minimum.

Native dry sizing previously returned no size. It now measures loose
child bounds without moving the live children. The authored pinned
case and 28 focused native checks passed. This adds no original
registration credit.

## Dry baseline follows the reference measurement order

The authored pinned probe places 32 px and 16 px FlutterTest glyphs
in a row before measuring both the wide and overflowed constraints.
With downward overflow order the dry baseline is 24 px in both
cases. With upward order it is 20 px for the row and 12 px for the
column. The already laid-out wide row keeps its 20 px actual baseline
regardless of overflow order; the dry calculation uses a running
tallest child rather than the final centered paint position.

The native dry baseline now applies those same rules without moving
the mounted glyphs or modifying actual baseline reporting. This adds
no original registration credit.
Both pinned authored checks and 36 focused native tests passed.

## Intrinsic row or column uses minimum child widths

Two FlutterTest "aa aa" children produce intrinsic widths of 48 px
(minimum) and 108 px (maximum) including spacing. At width 55 the
reference height query is 10, even though a dry layout at the same
width measures a 55 × 23 column. At width 47 the intrinsic height
is 43. A real IntrinsicHeight wrapper at width 55 chooses 55 × 10.

The native implementation now uses minimum child widths for this
intrinsic threshold rather than simulating a full layout. The pinned
negative control also verifies an intrinsic OverflowBar cannot run a
constraint-dependent LayoutBuilder to answer that question. All four
authored Flutter checks and 32 focused native tests passed. No new
original registration was counted.
