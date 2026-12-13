# Stack parent data across mounted updates

All six original registrations in
`packages/flutter/test/widgets/parent_data_test.dart` passed on
pinned Flutter 3.50.0. This batch implements native pairs for
two of them in `crates/incular-widgets/tests/flutter350_stack_parent_data.rs`.

- **:51, control:** the same Stack goes through the original red, green and
  blue decorations, unpositioned and individually positioned. Right/bottom
  updates remove old edges; opposing edges really constrain layout. A
  no-op Container and an ordinary Builder transparently pass the data to
  the correct decoration. Two independently triggered stateful flips
  repaint the real box while keeping its positioning. The final empty Stack
  has no surviving child. Native assertions read resolved layout offsets
  as well as all six actual parent-data fields.
- **:373, global key:** the same colored decoration moves from a direct
  Positioned child into an outer DecoratedBox and back. The positioned
  data belongs to the outer decoration when wrapped, never to the
  nested one. The keyed decoration keeps both its element and render IDs
  and its final on-screen position.

The dedicated Stack diagnostic in `stack_test.dart:726` also passed on
Flutter. Unlike Flutter, Incular deliberately permits a bare Stack and
uses left-to-right for default alignment when no direction is given.
The old native test expected the opposite of this documented behavior.
Its replacement checks the empty case, the actual default x/y of a child,
and an explicit physical-center control. That registration is a confirmed
behavior difference, not missing evidence.

All 17 focused Incular Stack layout, parent data, and retirement tests
passed. The standard and custom parent-data rejection/lowering cases
in the Flutter file are separate.

## Flex allocation through a stateful builder

An authored pinned Flutter regression places a stateful builder between a
100 px Row and an Expanded child. After a 20 px fixed child, changing the
builder's flex 1 → 3 → 1 apportions the remaining width
40/40 → 60/20 → 40/40 with the existing elements and render objects.
The maximum intrinsic width under the same weights is 50 → 80 → 50.

Incular initially laid out the built child at its natural width of 5 px,
because the Row inspected the builder rather than its Expanded output.
Live flex layout now resolves parent data through constraint-independent
builders before distributing space. Dry queries read the materialized
output without executing another build. The native regression checks both
positions and sizes, retained identity, intrinsic widths, and that exactly
one build runs per weight update.

The authored Flutter test and 41 focused Incular cases passed. This probe
does not add an original-registration row.

## Incorrect parenting and competing writers

Pinned Flutter rejects conflicting Positioned writers, a Positioned under
Row, and an Expanded under Stack even if that Stack itself is inside a Row
(`parent_data_test.dart:291`, `:425`). The Incular baseline silently
completed both malformed layouts instead of returning a diagnostic.

Debug layout now checks the real owning render through ordinary builders and
other parent-data proxies. It rejects both writes to the same parent-data
type, and supplies the writer, expected type, actual owner/type and
ownership chain in a structured error. The check precedes a cached layout
return; the release layout path is unchanged. The mounted test recovers to
an empty Stack after each failure. Sixty-six focused Incular cases passed,
including animated positioning, retained decorations and live/dry Flex.

The behavioral rejection now agrees. The original registrations also
assert the entire Dart wording and Dart-specific ownership context;
the native diagnostics intentionally use the actual Rust widget chain
and shorter guidance, so both registrations retain a paired diagnostic
difference. The arbitrary custom Dart ParentDataWidget subclass cases
(:201 and :458) remain separate.

## Mounted intrinsic sizing with Expanded children

A bounded Row can return correct dry measures but still fail inside a
mounted IntrinsicWidth. The native baseline actually threw UnboundedFlex
for both a direct Expanded Row and a stateful Expanded Row. It did the
same for an Expanded Column under IntrinsicHeight. Pinned Flutter lays
out all three, while both engines reject a genuinely unbounded Expanded
Row without the intrinsic wrapper.

The mounted probe now uses the same main-axis flex budget as dry
measurement. It resolves ordinary builder output without supplying
speculative constraints to that builder and measures flexible items'
intrinsics before issuing finite constraints to the Row or Column.
A direct Row and Column each size to 50 px on their main axes. A
StatefulBuilder changing the Row's flex 1 → 3 → 1 produces widths
50 → 80 → 50 and flexible widths 15/15 → 45/15 → 15/15; the
retained child identity and one build per update are verified.

Four authored Flutter comparisons and 32 focused native layout,
intrinsic, and builder cases passed. This does not add any original
registration credit.

### Constraint-dependent builder boundary

An ordinary Builder can disclose its retained child before layout.
A real LayoutBuilder, by contrast, must not be executed to guess an
intrinsic size. In the native baseline, the mounted intrinsic wrapper
accepted such a composition and ran the callback, while checked queries
only reported a missing result. Pinned Flutter reports a diagnostic
before invoking the callback.

An intrinsic probe now rejects the constraint-dependent form in debug,
both directly and under a flexible child. Checked native intrinsic and
dry layout APIs return the two exact reference diagnostics; unchecked
queries still report no result. A tight width that skips the intrinsic
probe continues to call the builder once with its real 100 × 20
constraints, and none of the four intrinsic queries or dry layout runs
it again. This leaves ordinary Builder and retained StatefulBuilder
measurement intact.

Two authored Flutter comparisons and 34 focused native tests passed.
These probes are not additional registrations.

## Competing writers and a changed render owner

The unchanged pinned `widgets/parent_data_test.dart:201, :458` passed.
A native PositionedDirectional and a separately generated Positioned
each resolve to a writer of the same StackParentData family as the
nested positioned child. Both attempts fail with a structured error
identifying the actual resolved edges and ownership path. Returning
the same tree to a valid child succeeds after each failure. This
matches collision behavior, not Dart's subclass-specific names or
generic ParentDataWidget API.

A globally keyed native box starts with default Stack parent data,
receives (7, 11), then moves under an IndexedStack and immediately
reports the new (19, 23) positioning and actual bounds. Its original
element and render ID survive. This verifies built-in compatible
owners, not the upstream fixture's arbitrary typed string field or
user-supplied render subclasses, so :458 stays partial. Six native
parent-data diagnostics and retained-layout tests passed.

## Intrinsic sizing must not lay out a Stack to guess its size

The authored pinned `layout_builder_intrinsic_boundary_reference_test.dart`
compares Stack, IndexedStack, and a Positioned with all offsets unset.
An intrinsic width query rejects a participating LayoutBuilder before
running its callback. A genuinely positioned LayoutBuilder contributes
no intrinsic width: an ordinary 30 × 10 sibling determines the stack
extent, and the positioned builder runs once at its real tight 17 px
width during actual layout.

The native baseline ran a non-positioned builder when a dry query
returned no result, because the fallback laid out the whole Stack.
The normal dry result still short-circuits. The fallback now measures
only non-positioned children and forwards the existing unsupported
intrinsic diagnostic instead of running application code. The original
positioned path still invokes the builder exactly once. All four
authored Flutter checks and 24 focused native tests passed. These
authored checks add no original registration credit.

## Non-mutating Stack and IndexedStack size

The authored `render_stack_dry_layout_test.dart` measures both render
stacks under all three fit policies. Ordinary children measuring
21 × 9 and 15 × 25 yield 25 × 25 for loose and passthrough with
a 25 px parent minimum; expand gives 100 × 80. IndexedStack still
uses both children even when only the first paints. An all-unset
Positioned participates; the separate 90 × 60 overlay with actual
positioning takes no part in the measurement and is laid out only
with the real layout. The dry query leaves the cold stack unlaid-out.

Empty stacks fill 80 × 60 with bounded constraints and take the
13 × 16 minima when the width is unbounded. A positioned-only stack
fills under bounded constraints, but Flutter rejects the unbounded
case. The native optional dry query returns no size for that case
rather than claiming a finite result. It reuses the existing
stack-size calculation without measuring the positioned subtree.
These authored comparisons add no original registration credit.
Both pinned authored tests and all 24 focused native checks passed.

## Dry text baselines follow projected stack placement

The pinned and native tests use FlutterTest glyph metrics and an
actual 120 × 100 stack. A dry request at 120 × 70 changes centered
text from baseline 55 to 40, and bottom-positioned text from 92
to 62. Top-positioned text stays at 18. A plain Stack takes the
lowest numerical baseline (18); IndexedStack uses only the selected
child and returns none with no selection. Dry queries preserve the
live size and placement until actual layout.

Incular now measures the same stack size first and calculates the
positioned child's bounds and offset without changing layout state.
Three pinned authored tests and 33 focused native checks passed.
This does not add an upstream registration.
