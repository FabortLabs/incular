# Inline WidgetSpan scaling

The exact originals `widgets/text_test.dart:354,411` passed on pinned
Flutter `ab2912035e160d9cad6306df307576da6128ebdb`.

- At a 1× factor the inline RichText is one 14 px line. Updating its
  containing Text to 5× retains both elements and lays the raw child in
  160 px of unscaled width. The child wraps into three lines and the
  scaled widget and containing paragraph occupy 210 px vertically.
  The same transform applies to paint positions and pointer hits.
- An empty Row inside a span at 0.95× under the original
  502.5454545454545 px constraint lays out without a rounding exception.
  The scaled wrapper clamps its result to the paragraph constraints.

WidgetSpan's scale derives from the effective font size, and scales layout
dimensions and baselines as well as painting. Its retained child is not
replaced when the scaler changes. The focused native checks, including
the previous inline accessibility and paint-order cases, passed
(54 tests). The optional widget devtools feature also compiles and
now exposes a configured text width basis.

## Accessibility order and tight fragment bounds

Pinned `widgets/text_test.dart:1011,1066` both passed. The native cases
mount the five original spoken fragments on an 800×600 paragraph in
source order. The link exposes activation, and the inline node retains
its RTL direction and 20×40 local box while its reported global bounds
follow the same scale transform as its paint and pointer geometry.

At 2× the 80 px inline widget makes the line taller, but the four
surrounding text accessibility rectangles cover just their own tight
28 px glyph boxes with 4 px padding. The native test checks all four
exact Flutter rectangles. Before the fix the first rectangle started
at y=-4 and covered the full 80 px line, instead of starting at y=48.
The focused paragraph and inline accessibility regressions also passed.

## Links across mixed reading directions

The pinned originals `widgets/text_test.dart:902,975` passed. Native
accessibility preserves the five logical fragments through the exact bidi
embedding and override controls, and matches all five reference rectangles.
Each subsequent fragment uses the previous fragment's last visual box
direction, rather than the containing paragraph's LTR direction. The Tap
recognizer exposes an accessible link and the LongPress recognizer exposes
long press without assigning link role. The plain "click me" rich-text
fixture exposes a single link. The 16 focused native cases passed.

## Offscreen link reveal

Pinned `widgets/text_test.dart:745` passes. The native runtime mounts the
original 200 px text and blank lines in a single-child scroll viewport.
The visible text remains announced; the offscreen link retains its
label, link role and activation but is marked hidden. An accessibility
ShowOnScreen request reveals the fragment's own rectangle, not the
larger paragraph, and updates the same node to visible after scrolling.
The new case and 17 adjacent runtime text and viewport tests passed.

## Empty, combined and replaced spoken fragments

All four pinned `widgets/text_test.dart:662,702,809,857` originals
passed. A visually nonempty span with an explicitly empty spoken label
still has its own extent and does not absorb the following link. Plain
neighboring spans combine on their own side of the link. A replacement
label changes only what is spoken, not the adjoining link or literal
text geometry.

The pure hard-break span in the overflowing fixture is also retained.
The authored `text_blank_line_semantics_geometry_test.dart` Flutter
probes verify two 14 px zero-width boxes, including propagation across
mixed nonempty and empty lines. Mounted native checks verify their
exact padded accessibility union in LTR and RTL and with preceding
visible text. Hard breaks do not create any glyph width or add boxes to
the editor's ordinary visual selection API. Nineteen focused native
fragment and inline-scaling checks passed.

## Dry and intrinsic layout with real inline widgets

Both pinned originals `widgets/text_test.dart:1621,1662` passed.
A paragraph around the original 200 px vertical Wrap is laid out at
264 px by IntrinsicWidth; its explicit maximum intrinsic width is
264 px and its minimum is 200 px. With the nested "one two" paragraph,
intrinsic heights under 100 px are 14 px at 1× and 56 px at 2×.
Unwrapped intrinsic widths are 98 and 196 px, respectively. These
measurements retain the same mounted paragraph, child geometry and
cached live layout even when alternate constraints are queried.

The dry path measures actual inline children with the prescribed
constraints before shaping. An intrinsic width ignores the child's
height; an intrinsic height uses its dry size and applicable
baseline. The same real inline geometry is available to dry size
and baseline queries. Thirty-eight targeted native tests passed.

## Inline semantics elision

All four pinned `widgets/text_test.dart:1370,1437,1491,1551` cases pass.
Their native counterparts mount an empty first slot and check that it
does not displace the link, reorder later slots, or lose either of two
real nodes in one slot. The clipped case retains the visible placeholder
and the following link, but does not publish the later out-of-clip node.
The first fixture also verifies the exact 800×600 logical root and
the link rectangle (-4,-4)–(74,18), with the view's 3× device ratio
retained separately from logical bounds.

This completes the mounted comparisons for all 55 original cases
registered in pinned `widgets/text_test.dart`.
