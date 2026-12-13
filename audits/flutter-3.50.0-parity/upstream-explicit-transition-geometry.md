# Explicit widget transition geometry

Pinned `widgets/transitions_test.dart:10,162,187,209,238` passed, along
with the four native tests in `flutter350_explicit_transition_geometry`.

- Completed FadeTransition widget diagnostics format without throwing.
- AlignTransition moves a retained 120 × 40 child through exact left,
  midpoint, and bottom-right positions. Independent 0.3 × 0.4 factors
  keep the 80 × 50 child itself unchanged, while its enclosing align
  box remains 24 × 20. A curved transition also lays out and paints
  with a zero-area viewport.
- RelativePositionedTransition uses all four physical insets in an
  RTL Stack. Actual child rectangles are (0, 0, 630, 340) and
  (50, 100, 665, 420) at 0 and 0.5, with the same retained child.

## SizeTransition alignment and clipping

All six pinned SizeTransition cases (:286, :322, :359, :421, :484
and :512) passed. The actual mounted transition clips a 100 × 100
child to 0, 50, and 100 px in the animated axis and never rescales
the child. An independent fixed cross-axis factor survives reverse
motion and a genuinely zero-area viewport paints without error.

The public two-axis `alignment` works separately from the old
`axis_alignment`. In RTL, explicit top-left keeps the child's
origin (0, 0) at each sample; the untouched directional default
places it at x=100 with y=-50, -25 and 0. The authored
`size_transition_physical_alignment_test.dart` asserts both
results in Flutter. An animation driven by a typed f32 tween
can now feed the transition without copying values to a second
controller. All 17 focused native transition tests passed.

## Matrix and rotation transitions

Pinned :540, :608, :633, :704 and :725 passed. The matrix transition
samples full 4 × 4 translations at 0, 0.5 and 0.75; the mounted
child paint matrix retains its Z component as well as X and Y.
The chosen top-right pivot remains installed.

A live rotation animation moves the mounted child to the exact
basis coordinates at zero, one-half and three-quarters of a turn,
keeping the original top-right point fixed. An elastic curve also
lays out and paints at zero area. Both paths use the existing wgpu
XY projection and retained scene; a matrix outside that projection
is not silently approximated. All 22 focused native tests passed.

## Fade stages, transient matrix filters, and empty layouts

Pinned :756/:795 sample both fades at 0, .25, .5, .75 and 1.
The box fade retains its child and reads those exact controller
values. The sliver fade keeps one layer and emits alpha bytes
0, 64, 128, 191 and 255. Previously a direct value change only
invalidated the sliver during compositing, one frame too late
for standalone layout. Its observed opacity now invalidates the
current frame; complementary fades cannot cancel each other out.

Pinned :841/:939/:1030 use an image filter even when the requested
quality is `none` and the matrix is identity, but only during the
active samples. Native checks the presence and exact matrix of the
nearest-sampling pass at .25, .5 and .75, the retained child and
layer identity, and no capture at either endpoint.

Pinned :911/:1008/:1281 also pass the mounted zero-area layout and
paint checks for matrix, scale, and text-style transitions. All
33 focused native transition, transform, and sliver opacity tests
passed.
