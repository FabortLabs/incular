# RawScrollbar track ink, border, and corners

The Flutter 3.50.0 originals in `widgets/scrollbar_test.dart` at lines
2423, 2459, and 2498 were paired with mounted Incular display-list tests
in `flutter350_raw_scrollbar_paint.rs`. At an 800×600 viewport the
opted-in right track spans x=794–800 and y=0–600, with a one-logical-pixel
butt-capped line at x=794 before the thumb. Its fill and edge default to
alpha 8 and 26 respectively; independent color overrides preserve their
opacity. Track and thumb radii are separate, and neither alters the edge's
opt-in policy.

The additional pinned probe `raw_scrollbar_track_paint_test.dart` checks
that passing a color alone does not show an edge: Flutter records a
transparent line, while Incular skips that invisible draw. An explicitly
transparent fill does not suppress the opted-in border. Native tests also
check the physical inner edge on all four sides. Incular's pre-existing
nontransparent style field remains a fill-only extension when visibility
is unspecified.

Four pinned upstream tests, one authored pinned probe, and 17 focused
native paint/padding tests passed. Upstream line 570 remains partial:
that standalone painter test captures *nominal* radii bigger than the
shape before rasterization. Incular's analytic retained rounded-rectangle
command already normalizes out-of-range radii rather than exposing
equivalent pre-rasterization arguments. No whole-image comparison claimed.

## Explicitly hidden thumbs

The original `scrollbar_test.dart:2538` and the native debug fixture
both reject an explicitly visible track with an explicitly hidden
thumb. Native rejects either builder order and rejects a conflicting
style before changing an existing scrollbar. Leaving the thumb
visibility unspecified still accepts the descriptor, as in Flutter.
The original and 18 focused native paint and padding tests passed.

## Standalone ScrollbarPainter

The pinned originals at lines 601, 1662, and 2358 passed. The public
native painter uses the same track/edge/thumb paint commands and
geometry as the mounted scrollbar. It rejects missing direction and
orthogonal explicit orientation before emitting any commands. No
unmeasured, non-scrollable, or infinite range draws a thumb.
Configuration comparison includes every original property, effective
overscroll minimum, shape, and opacity-animation identity. Updating
only scroll metrics does not substitute for delegate repaint comparison.
Rust surfaces validation as a typed paint error rather than a Dart
assertion. These checks exercise the standalone painter, not implicit
controller attachment or a new policy for the mounted scrollbar.

Native tests also verify the actual rounded commands and separate track
and thumb colors during a fade, no unsolicited border, and redraw
notifications for changed scroll metrics and opacity. Line 570 still
remains partial because standalone Dart Canvas sees the two nominal
oversized radii before rasterization, and Incular submits fitted radii.
All 77 selected native checks passed, covering the standalone painter,
raw paint, padding, pointer hit tests, and two-dimensional scrolling.

## Tiny track and thumb in actual raster output

The unchanged :570 original passed again. A pinned Flutter
companion draws the original standalone 600 × 10 scene with its
2.5 px thickness, 3.5 px minimum extent, 3 px thumb radius and
2 px track radius. It also renders a visible-track control, then
captures both with pixel ratios 1 and 3. These are real painter
captures, not assertions against a fake canvas.

The native Vulkan/wgpu replay matches 119,908 of 120,000 RGBA
pixels. Overall ink bounds, solid interior colors, and the absent
default track all match. No pixel acquires ink outside Flutter's
paint. The four frames differ only on rounded edges (10 and 28
pixels without a track, 13 and 41 with the visible track). The
regression confines tolerated differences to those regions and
bounds opacity and premultiplied color separately.
INCULAR_SCROLLBAR_RADIUS_REQUIRE_EXACT exposes the remaining
fringe differences.

The :570 registration is now paired with the known distinction:
Flutter's test records the requested radii before rasterization;
Incular's retained painter stores the fitted radii. The original,
pinned raster probe, and 21 focused native checks passed. The
authored raster scenes add no registration credit.
