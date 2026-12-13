# Flutter 3.50.0 viewport reveal

## Leading, trailing, and subrectangle geometry

Pinned rendering/viewport_test.dart :91/:145/:201/:257 all passed.
The native fixtures mount the public ListView with twenty explicit
100 px rows, a 200 px viewport on its main axis, and a 300 px initial
offset. Without an explicit item extent, the old native extent index
still used a 48 px estimate for rows before the initial cache window.
It reported 448 instead of 500 for the leading edge of tile five.

The explicit ListView now recognizes a unanimous positive tight extent
among its already-described children. That uses the existing fixed
viewport path without mounting or measuring offscreen rows. The
variable fallback and caller-supplied item extents, prototypes and
builder extents are unchanged. Correctness here is for actual known
uniform children, not arbitrary unmeasured variable children.

In each direction, the public read-only reveal query returns both the
offset and the rectangle projected into the viewport. Whole-child
leading and trailing offsets are 500 and 400. The (40,40,10,10)
subrect returns 540/350 on down and right, or 550/360 on up and left.
The four projected rectangles per direction match exactly, including
the reversed physical edge. The query leaves the scroll position at
300. It currently selects the nearest standard viewport and defaults
to layout bounds; it does not claim arbitrary visual overflow or
two-dimensional viewport parity.

An additional native control uses different 60 and 80 px rows. It
gets an unclamped reveal offset of 60 while the scrolling operation
clamps to the available 40 and leaves the row visible at y=20.
The focused native viewport, EnsureVisible and grid-cache suites and
the minimal facade check passed.

## Padded box sliver geometry

Pinned :314/:363/:413/:567 and the native CustomScrollView fixtures
use 100 px box adapters with 22 px physical leading-side padding and
23 px on the opposite side. The mounted box for the adapter at index five has the
same bounds as the one-box Flutter sliver. The query returns 747/647
down and right, and 748/648 up and left, for the whole box. A local
(1,2,2,2) subrectangle matches all eight pinned offsets, including
the reversed edges. None of the queries moves the controller.
The separate reverse-growth center case is still under comparison.

## Reverse growth uses the combined padding direction

Pinned :464/:515 place a padded box before the viewport center, where
growth opposes the viewport. Before the fix the native leading offset
was −123 rather than −122: padding selected the physical edge using
the viewport direction alone and ignored the sliver's growth. The
padding now uses their combined direction, matching all whole-box and
subrectangle offsets for up and left, including negative results
beyond the scroll range. The authored Flutter/native mirror also
checks down and right viewports with a reverse-growing box.

## Pinned headers in forward growth

Pinned :619/:679/:740/:801 and the native fixed-height header fixtures
return offset 300 before the header sticks. After jumping to 500,
the reveal query returns the current offset of 500, not its original
scroll origin. The 50 px header's projected rectangle remains against
the viewport's logical leading edge, physically y/x=0 or 350 according
to direction. The test uses a lazy list of twenty 50 px trailing rows
and checks the actual viewport position and rect.

## Pinned headers before the viewport center

Pinned :863/:923 exercise a pinned header in the reverse-growth side
of a centered viewport. Trailing-aligned reveal returns −300 before the
header pins and the current offset, −500, after it pins. Incular had
treated it as a moving box and returned −700 for the first query.
The layout now records which sliver actually pins. The reveal solver
uses the pinned edge only for rectangles that do not protrude from its
growth-leading edge, and shares the result with EnsureVisible. The
forward-growth header and ordinary negative-offset tests stay green.

## Automatic reveal of an oversized tile and implicit-scroll veto

Pinned :1419 and the mounted semantic ShowOnScreen route act on
300 px tiles inside a 200 px viewport. The native node carries the
full tile bounds. Before the fix its first reveal jumped from 300
to 400 even though the requested tile was already aligned. The
automatic solver now sorts the two aligned offsets and leaves the
current position alone while between them. Exact successive results
are 300, 100, 300, 100 after a jump to 250, and 300 after a jump to 150.
The native control checks both axes and both viewport directions.

Pinned :1319/:1367 and the native mounted nested controls keep the
horizontal viewport at zero when page physics disallows implicit
scrolling. The outer viewport moves 50 for the full-height box but
only 25 for the padded sliver's actual descendant. The semantic
route preserves the requested bounds rather than substituting the
entire inner viewport. Both controls already passed before the
oversized-tile correction.

## Automatic reveal across multiple viewports

Pinned :985 and the native public ShowOnScreen test mount a 10×10
grid of 100 px boxes from nested vertical and horizontal lists in a
200×200 view. Both controllers start at 400. The native test checks
all nine center/side/diagonal requests against the pinned offsets
300, 400, and 500 on each axis. Its two-second diagonal request
starts both controllers, moves both partway by one second and
settles both at 500.

Pinned :1236/:1252/:1268/:1284/:1300 compare two nested vertical
viewports. The outer viewport receives the inner viewport's projected
target rectangle rather than the previous world bounds or the entire
inner viewport. Exact controller pairs are (inner, outer):
(0,100), (300,200), (200,200), (400,200), and (0,200).
The render-facing API does not require a semantic node; the previous
section independently tests the accessibility action adapter.

## Runtime axis change and an offstage negative item

Pinned :51 and the mounted runtime both change a live 100×100
SingleChildScrollView from vertical to horizontal at offset zero.
The same admitted touch stream moves 10 px down and back without
scrolling, then 10 px left and back with offsets 10 and 0. No
synthetic controller movement stands in for the real drag.

Pinned :1188 and the native centered reverse list begin with the
first negative sliver item outside the 400×400 viewport but still
cached. A one-second ShowOnScreen request moves the controller in
the negative direction and the item's retained bounds enter the
viewport. This exercises the offstage target rather than the
already-visible center.

## Empty viewport at zero area

Pinned :2860 and the native mounted Viewport both lay out an empty
viewport at a zero-sized root, with a nonzero initial-offset request,
without failing. The laid-out viewport size is exactly zero. The
comparison does not assert that the native scroll controller preserves
an out-of-range offset for an empty viewport.

## Centered paint and hit order

Flutter's `rendering/viewport_test.dart:2274,2291,2315,2337` uses five slivers
around a viewport center and checks both paint orders and their inverse
hit-test orders. All four pinned tests ran and passed. Incular's
`flutter350_viewport_order` tests both orders with five mounted slivers:

- Default paint invokes each painter and flattens its display list in
  `[4,3,2,1,0]` order. Explicit `LastIsTop` produces `[0,1,2,3,4]`.
- A raw pointer down at the center of five overlapping translucent slivers
  reaches all listeners from front to back in the inverse order, not just
  the winning child.

Before the fix, the retained layer order was correct but custom painters
ran in logical child order in the default case. Paint traversal now uses the
same sliver slot order as layer installation and hit testing. The existing
`sliver_paint_order` regressions for the published scene and topmost hit
also passed. This did not change the wgpu renderer.

The centered hit comparator was rechecked after a nearby test failed.
The failure also reproduced on the previous commit: the synthetic
Flutter sliver includes the edge at logical growth coordinate zero,
while the original native stand-in used a plain box listener with its
physical top edge inclusive even for reverse growth. The native fixture
now mirrors the reverse listeners in growth space without changing
production hit rules for ordinary boxes. The unchanged four originals,
a new pinned probe at y=299, 300, and 301, and both native viewport tests
passed. The exact center hits both groups; one pixel away hits only its
own group, preserving the configured ordering.

## Nested box-to-sliver coordinate conversion

The eight direction/growth registrations at `rendering/viewport_test.dart:1962–2039`
passed in the pinned SDK. The Incular
`nested_box_padding_converts_to_scroll_space_for_all_growth_directions`
fixture mounts the far target in a box with asymmetric inner padding inside
an equally padded sliver. Leading-edge reveal is exactly
`±5 × 356 + 44` (down/right) or `±5 × 356 + 68` (up/left). The target's
projected edge lands at 0 or 400 in viewport coordinates, and the query
leaves the controller at 0. The target is kept mounted by increasing the
cache extent, not by scrolling to it.

The exact mismatched-axis registration at line 2050 passed again.
Incular's existing explicit-axis query now has a mounted counterpart in
the same nested-padded-sliver fixture. Supplying the wrong axis gives the
exact default-axis offset and projected rectangle in all eight cases,
including the original vertical, reversed, reverse-growth combination.
The controller never moves. The reveal and two neighboring grid targets
passed 26 focused checks.

## Visible pinned header and an inner viewport with no outer cache

Both `rendering/viewport_test.dart:1479,2061` passed in pinned Flutter.
The matching mounted Incular regressions are in
`flutter350_viewport_show_on_screen`:

- A variable-size pinned header collapses to 100 px and stays at y=0.
  Revealing the already-visible header leaves the controller at 4500.
  Revealing the box after it from offsets 3600 (upstream) and 3400
  (partly visible) moves to 3200 and places the box at y=100, clear of
  the header. The checked-in Dart probe `viewport_pinned_geometry_test.dart`
  verifies these exact positions and offsets in Flutter 3.50.0.
- With a zero-cache outer viewport, a full-height tile begins at y=300
  in the inner viewport. After reveal it occupies y=0–300; the inner
  controller moves to 300 and the outer stays at 0.

These results do not establish floating-header expansion on reveal.

## Unbounded viewport constraints

All four nested-axis tests at `rendering/viewport_test.dart:2142–2190`
and the shrink-wrapping test at line 2751 passed in the pinned SDK.
The mounted Incular tests in `flutter350_viewport_constraints` verify the
matching worded diagnosis for both axes, including the empty shrink-wrapping
case, and ensure the invalid inner viewport does not attach its controller.
An expanding viewport requires both axes to be bounded in debug builds;
a shrink-wrapping viewport still accepts an unbounded main axis and measured
50 px there in each orientation. Previously the invalid fixtures laid out
silently, commonly with a zero extent. The release path is unchanged.

The direct `RenderViewport` and `RenderShrinkWrappingViewport` intrinsic
diagnostic at :2212 now pairs; see Checked viewport intrinsics below.

## Viewport layout correction budget

The pinned `rendering/viewport_test.dart:2822` and Incular's
`flutter350_sliver_viewport_correction` accept five offset corrections
from each of 30 top-level slivers in one frame, and reject a single sliver
that still requests corrections after the tenth layout. Previously the
viewport limited the whole sequence to ten corrections and allowed an
eleventh attempt even for a single sliver. The new limit scales with the
number of top-level slivers and counts the attempt that must accept the
offset. The extra one-sliver checks verify success with nine corrections,
failure with ten, and no publication of an unvalidated controller offset.
The separate shrink-wrap measurement guard was not changed.

The authored `sliver_correction_cold_range_test.dart` probes the accepted
position as well as the attempt count: 150 corrections publish 150 px
in the first layout, even though the 600 px viewport has final scroll
bounds 0..0. Flutter then settles its idle position to 0 on the frame
clock. The previous Incular position stayed at 150 indefinitely. Incular
now queues idle recovery only after accepted geometry has published its
final bounds. It does not snap the initial layout, schedule a spring
for an in-range position, replace an ongoing scroll activity, or keep
a rejected layout's corrections. The unchanged :2822 original and the
authored Flutter probe passed, as did 32 focused Rust checks across
corrections, padding, layout builders and centered viewports. This
extends the existing comparison and adds no new registration credit.

## Shrink-wrap bounce and Apple platform defaults

Pinned Flutter and the mounted Incular
`flutter350_viewport_shrink_overscroll` suite exercise
`rendering/viewport_test.dart:2481,2529,2579,2622,2670`. A touch drag by
25 px produces exactly 25 px overscroll and the corresponding painted
item displacement at both edges. On release the virtual-clock frame loop
settles back to the exact original edge. This holds vertically and
horizontally, with explicit bouncing physics and with the default iOS/macOS
platform policies. The platform variants here select the policies in a
Linux test host; they are not hardware tests.

A three-column shrink-wrapping grid with aspect-ratio sizing in a Column
with unbounded main-axis constraints also lays out and handles a real
drag in both Apple policies. Its finite viewport extent is about 88.22 px
and the short content stays at offset zero.

## Reverse-growing floating pinned header

The two pinned Flutter variants of `rendering/viewport_test.dart:1871`
and Incular's `reverse_growing_floating_pinned_header_reveals_without_unpinning`
check the centered 20-sliver sequence in both orientations. At offset
−4500 the header's trailing edge is at the viewport edge (400 px) and
revealing the visible header does not move the controller. Revealing
tile 9 at −3100 moves to −3000 to clear the obstruction. These cases only
cover a visible header and normal viewport reveal of content, not the
floating header's separate reveal-to-expand lifecycle.

## Shrink-wrap overscroll clips the translated content

Both pinned Flutter cases at `rendering/viewport_test.dart:2423,2452`
passed. Incular's mounted
`overscrolled_shrink_wrapping_viewport_never_clips_its_siblings` verifies
the same input and geometry. A 100 px drag holds offset −100 through
layout, the first tile moves from y=100 to y=200, and the retained scene
applies a hard clip to the translated tiles, not to the siblings. That
clip is exactly y=100–250 for the constrained viewport or y=100–240 when
naturally sized. On release both instances land exactly at offset zero.

Before this fix the initial shrink-wrap measurement published its
provisional zero viewport extent, clamping away a live bounce. The
measurement now informs sizing without being published as the actual
viewport dimensions. The existing shrink-wrap convergence and grid
regressions passed.

The pinned `shrink_wrap_overscroll_pixels_test.dart` probe and its
`flutter350_shrink_wrap_overscroll_pixels` WGPU counterpart replace the
original text with solid 14 px tiles while preserving its item and
viewport geometry. Both compare all 2,880,000 pixels across six 800 ×
600 frames: before the drag, at offset −100, and after settling, for
both viewport heights. The two half-opacity blue siblings keep exact
RGBA `(0, 88, 128, 255)` throughout. The bounced tiles stop on the last
pixel before each clip boundary, with no extra border, clear strip or
leak into the translucent sibling. Both focused probes passed. The
additional solid-color captures add no registration credit.

## Floating persistent header expansion on reveal

All ten pinned Flutter executions for the five registrations at
`rendering/viewport_test.dart:1589,1640,1690,1735,1803` passed (vertical
and horizontal). Incular's `flutter350_floating_header_show_on_screen`
verifies native descendant requests for four of the registrations:

- Opting into `PersistentHeaderShowOnScreenConfiguration` allows a
  collapsed 100 px header to expand to 300 px without changing the 4500 px
  scroll offset. A requested rectangle starting at −1 is trimmed at the
  growth-leading edge, so it does not move the viewport.
- A 3-second reveal at scroll offset 4500 retains the collapsed 100 px
  at 1 s and 2.7 s, reaches 105 px at 2.9 s, and finishes at 150 px.
  A second request for 300 px cannot retarget it while it is running.
  An unconfigured header does not expand.
- A 200 px cap or floor limits expansion, but never contracts a 250 px
  child. An idle programmatic jump to 3050 gives the natural 250 px
  extent. From far beyond the header, the first held 25 px reversal
  keeps the 100 px minimum; a further 100 px opens it to 125 px.
- A request from a descendant with 10 px of padding inside a
  sliver-opacity wrapper expands the 100 px header to 150 px for a
  140 px descendant rectangle. It schedules a frame with no scroll move.

Flutter line 1690 addresses the sliver render object itself, without a
descendant. The native equivalent addresses the mounted viewport and its
top-level persistent-header slot directly. Both axes expand from 100 to
300 px at offset 4500, including a second request beginning at −1 px,
without remounting the header or moving the position. Requests addressing
a tile or an absent slot are rejected. Both pinned executions and the
focused native replay passed.

The authored timing probe checks both samples in each direction. Flutter
starts the reveal tween from the full hidden distance (1500 px in this
scene), not a value capped at the 300 px header extent. The cap caused
Incular to show 135 px at 2.7 s, when Flutter still shows 100 px. A held
user reversal, unlike an explicit reveal, starts from the fully hidden
edge. Only the Flutter delegate-backed header uses the full distance;
Incular's separate resizing and natural headers retain their policies.
These timing probes do not add upstream registrations.

## Approximate clip query versus painted clip

Flutter's `rendering/viewport_test.dart:2709` now pairs. The retained
`WidgetTree::viewport_approximate_paint_clip` returns no clip for
`Clip::None` and viewport-local bounds for the default hard edge, even
if the sliver fits and no clip layer is painted. Other enabled clip
styles report the same bounds. Unknown children do not get a clip.

The native query and semantics share the sliver's retained overlap
adjustment, not a guess from the viewport-wide obstruction. Both
reference and native tests move a 20 px pinned overlap to each
physical leading edge (both axes, normal/reverse) and distinguish
a sliver outside paint and cache from a cached sliver explicitly
included in semantics. These authored tests add no registration
credit. One original Flutter and two authored tests passed; four
focused native targets passed all 35 tests, including paint order,
semantics, and actual clip-layer installation.

## Concurrent sliver animation clocks

A separate authored comparison, `concurrent_sliver_animations_test.dart`,
ran three simultaneous 200 ms opacity transitions in the viewport, a
main-axis sliver group, and a cross-axis group. In each arrangement the
animation values are 0.6/0.7/0.8 at the shared midpoint and 0.2/0.4/0.6
at the endpoint. A pinned follow-up checks the actual Flutter opacity
layers, whose bytes are 153/179/204 and 51/102/153, respectively.
Incular's `flutter350_concurrent_sliver_animations` checks the exact
normalized layer bytes and that each completion fires once. A short-circuiting tick previously let the
first fading sliver advance while the others were still opaque. All
siblings now receive each tick, and cross-axis lanes preserve compatible
animation state when rebuilt. Authored comparisons do not change the
upstream registration count.

### Actual Flutter and wgpu pixels across the clip edge

A separate pinned probe uses solid 14-pixel tiles in the same constrained
and unbounded shrink-wrapping layouts, with translucent siblings above and
below. The mounted Incular fixture is captured through its retained
repaint boundary and wgpu, not through the display-list inspector. All
2,880,000 pixels across six 800×600 frames matched byte-for-byte: before
drag, held at −100, and settled at zero, for both layouts. At the clip
edge the next row is the composited sibling (RGBA 0, 88, 128, 255), not
an underlying partially alpha-blended tile. The first settled raster is
also identical to its own initial frame.

This is stronger clipping and compositing evidence, but substitutes
color-coded tiles for the original fixture's glyphs. It does not itself
pair those original text-containing golden registrations (:2423 and :2452).

```bash
mkdir -p .tmp/viewport-shrink-raster
export INCULAR_VIEWPORT_CAPTURE_DIR="$(pwd)/.tmp/viewport-shrink-raster"
bash audits/flutter-3.50.0-parity/run-reference-linux.sh probe shrinkwrap_viewport_clip_pixels_test.dart
INCULAR_WGPU_REQUIRE_GPU=1 cargo test --locked --offline -j1 -p incular-parity-harness \
  --test shrinkwrap_clip_pixels -- --test-threads=1 \
  --exact clipped_overscrolled_content_does_not_paint_through_translucent_siblings
```

### Remaining glyph hinting mismatch in the original text scenes

The reference probe also replays the original measured `Text('Item n')`
rows, default tester text, translucency, clip, and gesture. It verifies the
original first/last row positions and collects complete frames. The native
harness uses the exact embedded FlutterTest font, not Ahem, and matches
the tester's 14-pixel white text on this view. Of the 2,880,000 pixels
checked, 2,876,430 match exactly. The remaining differences are exclusively
glyph edge samples (all x < 84): 770 before and after the drag for each
layout, 210 during the unbounded drag, and 280 during the constrained drag.
The sibling rows and clip geometry are exact throughout.

The opt-in 1× comparison remains deliberately strict and currently fails
with the unmodified font. The original registrations are paired using the
separate 3× replay below, not from the authored 1× capture.
See [the existing FlutterTest hinting diagnosis](upstream-editable-selection-paint.md#why-the-last-glyph-rows-differ).
The reference dump, production glyph path, and fonts are not modified to
make the test pass.

```bash
python3 audits/flutter-3.50.0-parity/extract-flutter-test-font.py \
  .tmp/flutter .tmp/viewport-shrink-raster/FlutterTest-embedded.ttf
export INCULAR_FLUTTER_TEST_FONT_PATH="$(pwd)/.tmp/viewport-shrink-raster/FlutterTest-embedded.ttf"
INCULAR_WGPU_REQUIRE_GPU=1 cargo test --locked --offline -j1 -p incular-parity-harness \
  --test shrinkwrap_clip_pixels -- --test-threads=1 \
  --exact clipped_overscrolled_text_matches_the_pinned_flutter_frame
```

### Compare the original 3× goldens

The two unchanged `viewport_test.dart` tests emitted their original
2400 × 1800 images using Flutter's local golden writer. The native test
mounts the same natural-height text rows with the exact embedded
FlutterTest face, verifies positions and rebound, and checks every pixel
against the bands in those images. Of 8,640,000 pixels, 8,638,530 are
exact. The 630 natural-layout and 840 constrained-layout differences
are only the top device row of each glyph, and none affect the red panel,
blue siblings, or exact clip edge. Both originals are **paired-mismatch**
for the font hinting difference. No font or renderer workaround was applied.

The focused native test passes only with the exact reference pixels or
the recorded glyph-edge values at those coordinates. Set
`INCULAR_TEST_REQUIRE_FLUTTER_FONT_HINTS=1` to make those known differences
fail the test. Generate the reference images by copying the pinned
`rendering/viewport_test.dart` unchanged into an isolated package with the
audit probe `pubspec.yaml` and using the pinned `flutter test
--update-goldens` on just the two named overscroll tests. This captures
output; it does not update any files in the pinned checkout.

## Reversed, shrink-wrapped and centered ensureVisible

All nine remaining unchanged `widgets/ensure_visible_test.dart`
registrations pass on pinned Flutter. Four reversed ListView cases
cover both axes, with and without shrink wrapping, from the exact
starting offsets. Matching native tests measure logical leading and
trailing edges after jumps and one-second animations. Already-visible
items stay still under the keep-visible policy; the first item outside
the opposite viewport edge moves into view, then returning to item zero
restores the initial geometry. The two forward shrink-wrap cases also
match the original clamped ends and animation results.

The transformed 100 × 100 descendant lands at the visible edges
of the viewport within 0.1 logical pixel after a half-turn. A centered
sliver viewport can reveal the full box inside an adapter using signed
offsets, moving from −125 to −200 and −225 to −400. Another viewport
tests all seven immediate alignments and the two timed reveals across
both sides of its keyed center. Actual retained bounds are checked
after scrolling; no case substitutes a calculated offset for the
mounted result. The different scroll wrapper API does not change
these geometry observations. Fourteen focused native cases passed.

```sh
r=audits/flutter-3.50.0-parity/run-reference-linux.sh
bash "$r" upstream widgets/ensure_visible_test.dart \
  'ListView ListView ensureVisible Axis.vertical reverse' \
  'ListView ListView ensureVisible Axis.horizontal reverse' \
  'ListView ListView ensureVisible negative child' \
  'ListView ListView ensureVisible rotated child' \
  'Scrollable with center ensureVisible'
bash "$r" upstream widgets/ensure_visible_test.dart \
  'ListView shrinkWrap ListView ensureVisible Axis.vertical' \
  'ListView shrinkWrap ListView ensureVisible Axis.horizontal' \
  'ListView shrinkWrap ListView ensureVisible Axis.vertical reverse' \
  'ListView shrinkWrap ListView ensureVisible Axis.horizontal reverse'
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_ensure_visible_upstream_parity -- --test-threads=1
```

## Checked viewport intrinsics

The pinned :2212 original and the mounted expanding and shrink-wrapping
counterparts have the same complete debug diagnostics, including the
different remedies for the two viewports. All four checked intrinsic
queries report the lazy viewport limitation without ever invoking a
1000-item child builder, attaching the controller, or substituting a
zero intrinsic extent. After a real bounded layout, the same queries
do not build more children or alter the published viewport extent.
Unchecked queries still return no value. The four viewport and four
nearby intrinsic tests passed, as did the separate 13 decoration
controls.

## Raw shrink-wrapping viewport clip policy

The pinned `widgets/shrink_wrapping_viewport_test.dart:12` registration
passed unchanged. Both raw viewport descriptors now expose clip policy.
A mounted shrink-wrapping viewport starts with hard-edge clipping and
retains its render identity when the scroll controller is replaced and
the policy becomes anti-aliased. The actual retained paint list forwards
one 800 × 600 clip using the requested coverage, not an added painted
border or a different rect. Switching to no clip removes that command.

A plain raw Viewport passes the same native paint checks; it is an
authored companion, not a second upstream pair. The two focused paint
targets passed six native checks.

```sh
cargo test --locked --offline -j1 -p incular-widgets \
  --test flutter350_shrink_viewport_clip_policy --test flutter350_viewport_paint_clip \
  -- --test-threads=1
```
