# Retained ConstraintsTransformBox

Pinned `rendering/box_test.dart:407,482,499,563,584` passed by
exact name. The previous LayoutBuilder lowered the transformed
constraints through a ConstrainedBox, which re-intersected them with
the original limits. The retained proxy now passes the transformed
limits directly to its child, sizes itself under the original limits,
and aligns the measured child. The width-only transform and fully
unconstrained transform retain the same 200×200 renderer. A typed
invalid transform returns a layout error before measuring the child.

With a 200×200 requested child and a 100×100 viewport, removing only
the width maximum gives a 200×100 child at (-50,0). Clipping uses the
chosen coverage only on overflow. The :499 counterpart now paints
the largest finite native size, as Flutter does in its coordinate
precision. Its child is finite at f32::MAX × 600 with equal centered
overflow on the left and right. Default and explicit Clip.none
report once and draw both diagnostic stripes. Every clipping mode
clips at the same 800×600 parent bounds without reporting or drawing
stripes. One pinned original and twenty focused native tests passed.
The native diagnostic queue is nonfatal rather than a Dart callback.

The same 100-letter, 30px flow case now wraps in a default paragraph
and stays on one line under the max-width transform. The separate
[engine comparison](upstream-long-word-wrap.md) verifies the
unbreakable-word fallback. See the later direct [paragraph intrinsic check](#paragraph-intrinsic-flow)
for the assertion in :563. A direct
painter still runs at zero area. The original empty-paragraph draw
boundary is compared separately below.

## Childless and zero-area constraints proxies

The pinned `widgets/basic_test.dart:1044` and :1078 originals
passed. A zero-area UnconstrainedBox with a direction-aware placeholder
and a genuinely childless ConstraintsTransformBox both finish layout
and paint at zero size. In the native retained check the childless
proxy does not allocate a fake child or invoke its constraint callback;
mounting and removing a real child keeps the original proxy renderer
and invokes the callback only while the child is present.

## Constraint transform labels

Pinned `widgets/basic_test.dart:1058` pairs. Built-in presets print the
actual transform label, alignment and optional explicit text direction.
The width-unconstrained case also mounts: the 100×100 viewport places
its 200×100 child at (-100, 0), confirming the diagnostic describes the
real transform. Custom callbacks can carry an explicit label, and an
empty label restores the preset name. Formatting does not execute the
callback; layout invokes it independently. The exact original, 19
focused native checks, and the default-feature-free public facade build
passed.

## Empty paragraphs and zero-area clipping

Pinned `rendering/box_test.dart:584` passed unchanged. The authored
`zero_area_paragraph_clip_test.dart` repeats its empty paragraph in a
100×100 mounted capture. Flutter records a paragraph draw, and Incular
does not allocate a glyph run for an empty string. Neither draws ink.
This is a paired command-level difference, not a visible mismatch.

The authored positive control puts nonempty text at the top-left of the
same 0×0 box, allowing the paragraph to size itself. Both captures show
magenta ink outside the box with `Clip.none`, and none with a hard clip.
The two 100×100 Incular wgpu captures with no visible ink are byte-for-byte
white. The native recording has glyph commands in the unclipped nonempty
case. Neither implementation reports overflow at zero area. This tests
clip policy and visible ink, not cross-renderer glyph-mask equality.

## Directional overflow placement

The pinned authored `constraints_direction_test.dart` and the retained
Rust fixture place a 200px child in a 100px clipped viewport: logical
top-start results in x=0 in LTR, x=-100 in RTL, and x=0 again when an
explicit LTR override is applied in an RTL subtree. The Rust node
retains its identity across direction changes. A logical alignment
with a mounted child requires a direction; the default physical center
does not. The authored check adds no upstream registration credit.

## UnconstrainedBox diagnostics and clip updates

Pinned widget cases :962, :980, and :991 passed. Rust's Display
now returns the same concise alignment, axis, and direction text
for an UnconstrainedBox. A mounted childless box keeps its renderer
when switched from the default clip to antialiasing. Mounting a
400×400 child in the same 200×200 box demonstrates the new clip in
the paint list, then restoring the default removes it.

Using a fresh centered 200×200 proxy per setting, the 400×400 child
produces a summary diagnostic only for the omitted mode and explicit
Clip.none. It reports 100 px on each edge. HardEdge, AntiAlias,
and AntiAliasWithSaveLayer produce no overflow report. Incular uses
its nonfatal debug diagnostic queue rather than a Dart error callback.
All 18 focused constraints and overflow tests passed.

The pinned ConstraintsTransformBox diagnostic at :1058 ran, but the
native type erases its callback; it has no stable transform label.
That diagnostic remains reference-only.

## Paragraph intrinsic flow

The native test now queries the minimum intrinsic height both on the
actual 100-letter paragraph and on its retained constraints proxy, as
pinned :563 does. With a 30 px limit the paragraph alone requires at
least twice the proxy's height. The proxy reports the child's genuine
unbounded single-line height, leaves the mounted geometry untouched, and
does not dirty layout. The maximum-height query agrees on the single
line. Pinned :563 and the neighboring zero-size paint control passed,
as did all eleven targeted native tests. The latter original still has
only partial coverage for its empty-paragraph paint assertion.
