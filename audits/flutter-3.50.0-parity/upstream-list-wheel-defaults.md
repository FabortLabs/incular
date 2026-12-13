# List wheel viewport defaults and construction

Pinned `widgets/list_wheel_scroll_view_test.dart` :18, :59, :76, :192
and :203 passed. The empty native wheel occupies the same 800 × 600
viewport. Checked native constructors reject negative diameter or
magnification and opacity outside [0, 1]; zero opacity remains valid.

The oversized native wheel initially emitted no viewport clip at all.
The retained render now evaluates the reference's untransformed content
overflow and applies its rectangular clip only when needed. The
native paint stream first contains a hard-edge clip for a 2,000 px
row, then antialiasing after an update to the same render object.
Explicit clip opt-out removes it; restoring the default does not emit
a clip for a 50 px row that fits. Returning to the oversized row
restores the hard-edge clip on that same render object. This adds
neither a painted stroke nor a different rendering backend.

Three focused native wheel checks and seven adjacent runtime wheel
checks passed.

## Controller attachment, saved selection, and measured rows

Pinned :86, :122, :186, :496, :514, and :534 passed. Native mounting of
an empty wheel announces its controller once and unmounting detaches
it once, even after three frames. The configured diagnostic label is
retained and appears in the controller's display text.

With a stable ancestor PageStorage key and fresh wheel/controller
instances, native selection starts at 2, moves to 20, restores 20
rather than the second controller's initial 25, and then uses 10
when offset storage is disabled. The actual selected row stays at
(200, 250), and logical offsets are 200, 2,000 and 1,000 px.

The one-row and 100-row wheels both use their full 800 × 600 parent.
A child requesting 200 × 200 is measured at 200 × 50 with an item
extent of 50, and still paints. Seven targeted checks and seven
adjacent wheel checks passed.

## Materialized window and delegate lifetime

Pinned :467, :585, :625 and :671 passed. Native mounted child windows
have exactly 4, 7 and 4 rows at selections 0, 8 and 15 out of 16.
Tightening squeeze from 1 to 2 increases the window from 7 to 13,
not all 20. Replacing a one-child builder with a two-child builder
mounts the new row and keeps the existing one. Updating the active
row's measured width from 200 to 100 to 300 keeps its center at x=400.

Flutter :552 also passed. Before the native fix, three calls rebuilt
the same positive item 100 when a wheel revisited it and changed
squeeze. The retained wheel now caches descriptors (including missing
results) for the current lazy delegate, without keeping their render
nodes mounted. It keeps the cache over geometry-only updates and
discards it on a new builder or child count. Native verifies one call
per visited index, along with replacement content and geometry.
The upstream test also jumps to negative indices, which Incular's
current builder does not expose. Its result stays partial.

Four targeted materialization and fourteen adjacent wheel tests passed.

## Programmatic selection and zero-sized layout

The pinned :1315, :1344, :1379, and :2038 registrations passed.
Native paint commands contain exactly rows 7–13 when starting at
item 10, and rows 0–3 on either jumping or animating to 0.
The animation API learns the live row extent rather than using the
constructor hint; a separate 0 → 6 move measures 300 px halfway
and 600 px at completion. An unattached request completes without
changing the wheel's initial position.

A zero-width, zero-height animated container produces a valid
zero-size mounted viewport without throwing. Ten focused native
tests and seven adjacent wheel controls passed.

## Changing child ranges during input

Pinned :407 passed. In the mounted native wheel, the exact child window
moves [1,2,3] → [0,1] → [0,1,2] as the data shrinks and regrows.
A real touch at x=10, outside the centered rows, expands the logical
offset to item 4 and mounts [3,4]. Shrinking the delegate again while
that pointer is still held clamps selection to item 1 and correctly
rebuilds [0,1], before releasing the pointer.

All six pinned and native variants for :368 verify that a 40,000 px
high-speed fling toward the leading boundary cannot leave item 0
in a builder with an unknown count but a finite range. This is the
leading-boundary scenario in the original assertion, not proof
of unknown-range trailing discovery. Six focused native tests passed.

## Authored regression: missing trailing child

Flutter's authored probe `wheel_builder_trailing_limit_test.dart`
starts at item 3 in a builder with no count and with rows 0–5. Building
the visible window discovers missing item 6 and publishes a trailing
limit of 500 px. An out-of-range jump settles on item 5, with its
actual center at (400, 300). The native mounted probe initially
reported infinity and could move into blank content.

The retained native layout now republishes a discovered child limit
before the frame ends, retaining the cached delegate and mounted
geometry. If the first missing index skips past unvisited rows, the
builder's contiguous prefix is searched by bisection. Visual clipping
still uses the delegate estimate as in Flutter, not the discovered
scroll limit. The authored Flutter probe and 24 focused native tests
passed. This authored comparison adds no original registration credit.

A native follow-up jumps directly to the unmeasured item 10,000. It
discovers the six-row prefix in fewer than 32 builder calls and settles
on item 5 at 500 px. The headless layout had the same initial publication
bug; it now reports the discovered limit in both the layout result and
the controller before returning, without emitting a premature selection.
Nine materialization, ten wheel configuration, seven adjacent runtime,
and seventeen wheel scroll tests passed.

## Fixed-extent fling notifications

Pinned :1591 and both :1640 platform variants passed. The retained
wheel previously never bubbled its controller's updates to an
ancestor NotificationListener. With that route connected, the
initial layout also emitted a spurious update from zero to the
configured starting item. The wheel now routes ordinary scroll
updates, but geometry corrections during layout do not masquerade
as movement. The listener is rebound on controller replacement;
explicit jump requests are not suppressed.

Mounted native tests replay all 50 timed touch deltas and observe
50 actual update notifications. The slow fling passes through
40,050 px, then returns to item 40 within 0.2 px of 40,000 after the
reference's one-second frame. The iOS and macOS policies pass
through 4,556.8267 px and settle at item 49 within 0.3 px of 4,900.
Both tests observe additional notifications during settlement.
The slow case retains Flutter's plain spring tolerance rather
than forcing an exact pixel after every possible frame cadence.
Two new tests and 19 adjacent native wheel checks passed.

## Back-facing rows do not paint or receive taps

Pinned :1955 passed. With a 120 px wheel, 55 px rows, diameter ratio
0.9 and squeeze 1.45, native keeps row 2 laid out but only runs
painters and submits draw commands for rows 0 and 1. Real touch taps
reach rows 0 and 1 and never row 2. A second native control tightens
squeeze without unmounting row 1: its unprojected center remains inside
the viewport, but it is neither drawn nor tappable while facing away.
Restoring squeeze draws and enables the same retained row again.

The retained paint walk, compositor layer list, and hit walk now use
the same front-facing subset. It is recomputed without replacing the
subset when the IDs are unchanged. This closes the backface case, not
the separate projective geometry and magnifier/opacity parity gaps.
Twenty-two focused native checks passed.

## Reveal geometry and show-on-screen

Pinned :1704, :1791 and :1821 passed. Native previously did not
recognize a wheel as an enclosing viewport for reveal operations.
It now centers the containing row, including when the target is a
descendant or only a local subrectangle. The geometry is computed
from that descendant's transform relative to the row, not from its
current position on the cylinder. Alignment zero and one, full and
partial bounds, and a horizontal axis request all produce the same
500 px destination as Flutter. The query does not mutate the offset.

The mounted show-on-screen path moves 300 → 500 → 700 → 900 px
and then animates back to 700 over two seconds with an intermediate
position. A native control checks that directional ensure-visible
policy will not move toward the end for a keep-at-start request.
Four focused native tests and ten ordinary viewport controls passed.

## Horizontal page gestures inside the wheel

Pinned :1924 passed. Mounted native replay sends the real touch
down, the 20 px slop move and the rest of the 800 px leftward
drag, then releases outside the viewport. The nested horizontal
PageView settles on page 1 while the vertical wheel stays at zero.
Twelve wheel checks and nine adjacent page-gesture checks passed.

## Authored regression: projected row coordinates

The pinned `wheel_projected_rows_test.dart` reads the actual
viewport-local paint transforms of all seven Flutter rows, including
row centers and both diagonal corners with off-axis fraction 0.15.
Before the fix, Incular's headless model projected the leading corner
of row 7 to (319.634, -41.481) instead of (333.185, 39.163). It had
applied the row's vertical displacement before the cylindrical
rotation that already supplied that displacement. The headless
geometry now projects from the centered input plane; the original
15 numerical control samples match within 0.002 px and map back to
their source coordinates. The expanded Flutter probe confirms 21
positions and taps all seven painted rows.

## Mounted projected row painting and taps

Pinned :1878 passed unchanged. Native mounting starts at item 10 in an
800×600 viewport with 100 px rows. The retained scene paints [7–13]
in order; raw touch selects those same seven rows at the projected
centers, with the default camera and again with off-axis fraction
0.15. Previously the mounted scene placed rows on a flat plane, so the
original five off-axis samples gave [8, 9, 10, 11, 12] instead of
[7, 9, 10, 11, 13]. The WGPU harness reads the real row color at all
seven measured off-axis coordinates and rejects a point outside the
wheel's content. Those same seven contacts reach the expected seven
row tap callbacks.

Each mounted row retains a projected compositing layer. A jump from
item 10 to 11 changes item 9's projection but preserves its layer and
source generation. Its source paint remains centered and hit testing
uses the same projection's flat-plane inverse before normal child
bounds and hit behavior. Painter invocation and hidden backfaces
remain covered. Routed event local coordinates and global semantic
geometry are separate from target selection; their projective parity
is still open.

## Magnifier bands and grouped opacity

Pinned :2022 passed unchanged with 20 empty rows, 20 px item extent,
and 0.5 outer opacity. Native records exactly one outer opacity pass,
even with empty row pictures. Updating the same wheel from 0.5 to 0.75
keeps that layer and uses alpha 191/255; changing to 1 removes it.
The renderer can skip empty raster work without losing the retained
layer structure.

The authored 400×400 magnifier fixture uses 60 px rows, offset 106,
1.5× magnification and 0.5 outer opacity. Pinned Flutter and actual
native WGPU readback now agree at all ten samples. The green
neighbor is dimmed to alpha 128 at y=154 and fully opaque at y=155,
the exact first centered pixel. Its magnified piece reaches x=127
at y=158. The selected blue stays opaque through y=244 and the
yellow outer pixel at y=248 has alpha 128. Both pieces of the green
row retain its source picture. The initial split verified texture
cache reuse; the current flat vector pass avoids that intermediate
texture when the source has no isolated effects. The original red
run showed opaque outer pixels and a missing green wing.

Both runtimes paint the magnified wings without extending the
cylindrical hit box: (127, 158) and (127, 185) miss; changing X
to 200 hits green and blue, respectively. The ordinary native
ScrollController had also started an unsolicited fixed-extent
settle at the fractional offset, temporarily suppressing all row
hits. Its default no longer starts that snap; the offset remains
106 through all four taps. Explicit physics and existing native
fixed-extent controllers remain available. This authored
pixel-and-touch test does not add another original registration.
Thirty focused native tests passed, including two mandatory WGPU
readbacks and the signed-wheel regressions.

## Signed fixed-extent bounds

The pinned infinite builder at :279 centers -1000 and +1000 after
jumps to -100,000 and +100,000 px. At :316 the pinned builder starts
at -10, paints rows -13 through -7, then flings to -15 and -5.
Both originals passed. The current mounted native wheel still uses
unsigned delegate and retained row indices, so both remain open.

The shared position now supports explicit logical endpoints, even
an entirely negative interval or two open ends. Native attachment
tests start item -10 at -1,000 px using the mounted 100 px row
extent rather than a constructor hint, clamp actual input at
-1,500 and -500, and publish a metrics change when an equal-sized
range shifts. Reattachment correctly restarts at -10; a stale
lease cannot overwrite it. The unattached position also permits
both ±100,000 px jumps in a genuinely open range. Twenty-six
focused native checks passed. These are scroll-position tests,
not a claim that the mounted wheel materializes signed rows yet.

The headless signed wheel now builds real rows at signed logical
indices while sharing the usual wheel's projection and hit geometry.
It centers -1000 and +1000 at the reference (200, 250), with only
seven rows per destination and no rebuild when revisiting a window.
A separate negative-only delegate resolves both endpoints from
large jumps with fewer than 35 builder calls total. Existing
unsigned wheel callers and behavior remain unchanged. Twenty-one
focused native tests passed. This is still headless: the exact
originals remain open until mounted rows and real touch flings match.

### Mounted verification

The exact :279 and :316 cases now match in the retained wheel.
The mounted infinite delegate centers -1000 and +1000 at (200, 250)
after the corresponding signed pixel jumps. A genuinely negative-only
delegate starts at -10, invokes the real painters in order for -13
through -7, and lands at -15 and -5 after two real 50-sample touch
flings. The earlier native drag stopped at -1,360 px when the lazy
viewport recycled the row that received pointer down. An accepted
scroll now keeps its capture with the still-live viewport when that
losing row detaches. Replacing the actual scroll owner still cancels.

The previous :552 partial is also closed: the mounted signed builder
follows the exact -10,000 → +10,000 → -10,000 px sequence, building
21 distinct rows once each and retaining only the destination window.
Twenty-three focused native wheel and scroll activity checks passed.
Mounted projected hit testing is tracked separately above.

### Looping signed delegates

Pinned :237 passed. A finite list can now loop in both directions
without clamping its logical position to zero. In the mounted test,
item 0 is centered at (200, 250); label 9 occupies the preceding
negative slot at (200, 150). Real jumps to +1,000 and -1,000 px
retain logical items +10 and -10 respectively while centering
label 0 again. An empty loop mounts no rows and publishes no
scroll range. Seventeen focused runtime checks passed.

### Authored verification: signed selection callbacks

Pinned `signed_wheel_selection_test.dart` verifies both signed
touch settlement and wrapped callback indices. For logical jumps
-1 → 9 → 10 → 10 the looping callback reports [9, 9, 0]; it
deduplicates the physical row, not merely the repeated label.
A signed drag starts at -10, reaches -12 without a callback, and
reports -12 only when the scroll activity ends. Initial layout is
silent in both cases. The retained wheel shares the existing
notification binding between unsigned and signed delegates.
Twenty-eight focused native checks passed; these authored cases
do not increase the original scenario count.

### Pre-transform paint window

Pinned originals :708, :753 and :792 ran unchanged. The retained native
picture contains the same ordered rows with the ordinary pixel-offset
controller, a 600 px viewport and a 100 px item extent. The jumps
0 → 1,000 → 9,900 paint [0–3], [7–13], [96–99]. A real 1 px touch drag
from offset 50 reaches 51 and adds row 4. At 250 → 349 → 350, the
trace changes [0–5] → [0–6] → [1–6]: row 0 paints with its last pixel
visible but not on exact edge contact. The native tests inspect actual
recorded rectangles, not just allocated or cached row indices. This
does not verify how those rectangles are projected onto the output.
Fifteen focused runtime cases passed at the initial comparison.
The separate projected-hit regression has since been enabled above.

An authored fractional-edge comparison takes a 3 px viewport and 1 px
rows through offsets 0 → 0.000005 → 0. The pinned Flutter painter
reports [0, 1] → [0, 1, 2] → [0, 1]. The retained native picture
incorrectly omitted row 2 because its trailing boundary used a
0.00001 px tolerance. The calculation now uses the reference's
double-precision half-open interval and excludes only exact boundary
contact. A mounted CustomPainter now verifies that row 2 records
when it enters and is unmounted on exact contact. The GPU may crop
that painter's perspective output entirely; paint invocation and the
final set of visible pixels are different contracts. Thirty-two
focused native wheel checks passed at the initial fix. This authored edge case does not change
the original registration count.

### Numerical paint matrices

Pinned originals :865, :930 and :1085 pass. The native mathematical
path now reproduces all 16 entries of the centered cylinder; all entries
also match across the four scroll, diameter and perspective situations
and the 0.5 off-axis cylinder. The centered magnifier previously composed
a flat zoom over the zero-angle camera, leaving e.g. -0.9 in matrix
slot 9 instead of zero. It now emits the reference's separate affine
matrix for the 1.5× flat zoom and -150 px Y shift, projecting the
center-plane sample at (400, 300) to (600, 300) with W = 1. The native
test observes this matrix on the laid-out row, not merely a preset.
The retained centered row now emits the actual paint matrix with all
16 expected entries for :865, including the nonzero depth coupling
terms, and unprojects to the same 200×100 source bounds. The mounted
multi-stage :930 and :1085 comparisons now follow below.

### WGPU projective compositor prerequisite

A focused native test renders one isolated retained source through the
new homogeneous paint command. The source has fractional placement and
two opaque colors. WGPU uses the projected W for clip-space vertices
and perspective-correct texture coordinates, without a second resample
pass or changes to ordinary affine instance sizes. Actual Vulkan
pixels match the inverse zero-plane map away from filtering edges,
respect the ancestor clip, and omit a completely behind-camera source
without allocating its texture. A conservative backdrop invalidation
path handles projected quads that straddle the horizon. Twelve focused
WGPU readback and pipeline contract tests passed. This is the renderer
prerequisite, not closure of mounted wheel projection or hit cases.

A retained projective layer now maps the source from its affine ancestry
into its projected destination. A drawn test scales the parent 2×,
translates it, then crops the retained image at a nonzero origin. The
correct red and blue pixels appear inside the trapezoid, and a changed
camera moves them without replacing the picture or changing the source
generation. A retained command test checks exact source and destination
bounds, a conservative finite-clip bound when a plane crosses the
horizon, and source invalidation on an actual picture update. The
normal affine layer and annotation suites passed. True projective
layer-link and annotation placement is not verified; the affine-only
metadata readers avoid reporting a misleading flat hit for it.

## Authored regression: captured projected listener coordinates

The pinned raw Listener probe presses the green wheel row at viewport
(200, 158). The local point is (50, 35.81996), not the flat Rust
baseline (50, 34). While the contact is held, a programmatic scroll
moves the wheel from 106 to 112 px. Moving the same pointer to
(205, 160) delivers local (55.02926, 37.87771) and delta
(5.02926, 2.05776); both must be computed through the original
cylindrical hit-test transform, not the new layout or a linear delta.

Native Listener routes now capture an inverse of the actual z=0
homography. A held route retains that mapping, while new hover or
wheel signals map against their current hit. Standard affine routes
still use the small affine mapping. Routed events preserve the
existing optional affine transform field and deliver accurate local
fields when no affine representation exists. This comparison does
not yet cover the separate gesture recognizer coordinate adapters or
the semantics tree's projected bounds and adds no original credit.

## Mounted startup and camera matrices

Pinned :930 and :1085 passed. An authored startup probe shows why
the former headless camera comparison was incomplete. With one
100 px row, an ordinary ScrollController still paints its initial
200 px position while both extents are zero. The actual child's
painted center is y=114.88297, then the next requested frames spring
back to zero and center y=300. An explicit jump to 300 similarly
paints y=58.28952 before returning to zero. Native formerly clamped
the initial position before its first paint, hiding the reference
matrix. The attached ordinary wheel now retains the startup pixels
and schedules its boundary spring, without changing fixed-item,
page, headless, or restoration startup rules.

The native mounted camera sequence with a single measured 200 px
child verifies all 16 entries for default, diameter 3, perspective
0.0001, scroll 300, off-axis 0.5 and the clipped 1.5× flat magnifier.
The case keeps the same retained wheel across its configuration
updates. Both new targeted tests passed along with 25 attachment
and metric tests, 19 wheel defaults, and 7 signed-wheel controls.
The separate authored pixels-and-spring check adds no numerator.

## Original placeholder image comparisons

Pinned originals :841 and :903 passed unchanged. A second isolated
run captured their unmodified test fixtures to PNG, and the native
harness captured the corresponding mounted RepaintBoundary using
real WGPU Vulkan. The rendered 800×600 extents agree exactly:
magnified (0, 250)–(800, 552) and curved (0, 48)–(800, 552).
Neither capture is missing a reference opaque pixel entirely, nor
has an extra opaque pixel entirely outside reference coverage.

Stroke coverage is not yet equivalent. The magnified case has
42,630 of 52,994 drawn-union pixels differing by more than one
premultiplied 8-bit unit, and the curved case has 69,514 of 90,831.
For example, on y=301 the Flutter center diagonals occupy x=336–463,
while the native filtered pixels reach x=315–484. The strict
`replay-original-wheel-goldens-linux.sh` comparison is intentionally
red for these originals; they do not increase the verified count.

### Draw the flat magnifier as vectors

WGPU now lowers an effect-free affine magnifier piece directly
through the normal vector path, preserving destination-scale strokes
instead of first rasterizing and resampling them. It retains isolated
rasterization when a descendant has an effect; a real GPU check proves
nested 0.5 opacity still reads red with alpha 128 at the magnified
placement and does not enter the direct path.

Replaying both original images after the change keeps the same
dimensions and extents. The magnified center band's pixels differing
by more than one premultiplied unit drop from 13,086 to 3,040, a 76.8%
reduction. On y=301 the diagonal's native range narrows from
x=315–484 to x=342–457 (Flutter x=336–463). Whole-image differences
drop from 42,630 to 32,584. The genuinely projective curved image
is unchanged at 69,514. Six focused WGPU tests passed, including
actual wheel touch and magnifier seam checks. Both original PNG
comparisons remain open; no fuzzy threshold turns them green.

### A single projected stroke

A minimal pinned Flutter probe draws one opaque 2 px horizontal
stroke through a perspective transform. The two nonempty output rows
have alpha 128 and 128. Native Vulkan WGPU's offscreen texture path
produces 172 and 121 in the same rows. Projecting the stroke mesh
directly and computing its fringe in destination space gives 143 and
128, cutting the per-column absolute alpha error from 51 to 15.
A cropped capture is identical at the matching pixels.

The direct path reuses the retained stroke mesh, avoids allocating
a source texture, and only accepts an isolated solid butt-capped
line. Thin lines, compound shapes, and nested effects keep the old
path. A broader experimental pass made some compound wheel edges
more opaque and erased six originally opaque pixels, so it was not
kept. Four focused required WGPU tests and the pinned authored
probe passed.

The two unchanged wheel captures were replayed after these changes.
Both continue through the fallback for their compound placeholder
strokes; their exact pixels are unchanged from this recheck's
baseline. Of the drawn union, 33,275/47,994 magnified pixels and
70,849/91,023 curved pixels differ; 32,671 and 68,989 respectively
differ by more than one premultiplied 8-bit unit. Extents agree and
neither capture has a wholly missing or extra opaque pixel. The
strict comparison remains red; neither upstream case is newly paired.

### Transparent sampling at projected source boundaries

A required WGPU readback renders the same projected opaque rectangle
with tight and padded offscreen source bounds. Previously the first
changed pixel, (5, 7), had alpha 255 with a tight target and 141 with
transparent padding. The source extent was effectively changing the
artwork. The compositor now maps actual fragment centers back through
the projection and weights bilinear taps outside the source as
transparent. It expands the sample footprint by half a texel without
allocating a padded texture. The readbacks agree throughout the 40×32
capture to at most one byte of interpolation rounding. Sixteen
focused WGPU tests passed, including retained images and crops.

The strict original wheel comparisons still differ. Extents and
opaque coverage checks are unchanged, while the maximum-channel
premultiplied absolute-error sum drops 2.76% for the magnified
wheel and 2.94% for the curved wheel. The magnified count above
one unit falls 32,671→32,607; the curved count rises 68,989→69,440
despite the lower summed error. No registration credit is added.

## The tap recognizer keeps the contact's original projection

The extended pinned pointer probe now also mounts a GestureDetector in
each wheel row. The touch goes down on row 1 at (400, 258), receives
its real tap-down callback, and stays held while the wheel jumps from
106 to 112 px. Moving only (5, 2) px stays within tap slop. The same
row taps on release at (405, 260). TapDown and TapUp report
local (50, 35.81996) and (55.02926, 37.87771), agreeing with the raw
listener on the same held route rather than with the new camera.

Both pinned probes and eleven focused native gesture and wheel tests
passed without a production change. This verifies tap coordinates
specifically, not every gesture adapter or projected semantic bounds.
There is no additional upstream registration credit.

## Accessibility uses the projected row rather than its flat layout slot

The pinned neutral semantics probe reads all four edges of the actual
semantic node relative to the logical window. At 106 px with the wheel
camera off-center, row 1 starts at (349.8087, 223.6516), not its flat
layout position (350, 224). Its semantic rectangle matches the actual
paint transform across 106 → 112 → 106 px and a camera-only move at the
same offset. The node keeps its identity. The probe also distinguishes
a point inside the row's projected shape from one inside only its
enclosing rectangle.

Incular now uses the mounted wheel's cylindrical projection for the
bounds and inverse point-action mapping. A camera-only change marks
the wheel's semantic bounds dirty. The ordinary affine bounds path is
unchanged outside wheel descendants. The native comparator checks the
pinned reference's numeric edges and both action points. The authored
Flutter probe and all 43 focused native wheel, reveal, and semantic
update tests passed. This does not add upstream registration credit
or assert operation with a physical screen reader.

## Public geometry reads the projected row placements

The pinned seven-row probe projects each mounted row's leading corner,
center, and trailing corner. At an off-axis fraction of 0.15, row 7's
leading corner is (333.18525, 39.16335), not the native layout slot at
(350, −50). Incular's paint-matrix and local-coordinate queries now
use that same retained row projection in both viewport and world
coordinates. Direct child paint transforms and the full matrix agree
at all 21 samples. The inverse projects back onto the row plane; an
affine-only query does not report an inaccurate flat transform.

Back-facing rows still preserve their layout coordinates and cannot
paint or intercept taps. Internal offscreen recording continues to use
the unprojected source plane, avoiding a second projection. Reveal
still centers the logical row independently of its current projection.
Thirty-six focused native wheel and scroll-accessibility tests passed.
This is an authored comparison and does not add original registration
credit.

## Accessible scrolling belongs to the interactive wheel

The [pinned wheel probe](reference-probes/test/wheel_accessibility_scroll_test.dart)
mounts eight 40 px items in a 120 px wheel. Its retained scroll node
reports offset 80, range 0–280, and the two vertical swipe actions,
with no horizontal action. An upward accessibility swipe selects
item 4 exactly once. Without snapping it stops at 176 px; fixed-item
physics settle within one physical pixel of item 4's 160 px position
at 3× scale. At 280 px the same node withdraws the forward swipe, and
a stale forward request does not move it past the last item.

Incular previously had projected semantic bounds for individual rows
but no scroll node for their wheel. It now publishes and routes the
live wheel position, and reuses the idle snapping path for fixed
items. The raw layout viewport remains distinct from the interactive
scroll view. Both pinned variants and 22 focused native checks passed,
including projected row hits, reveal, and PageView snapping. The
comparison uses host actions and does not exercise a physical screen
reader. No original registration is added.

The native AccessKit projection now has a checked host-facing control:
its downward scroll request translates to the wheel's upward swipe.
The same native node remains after reaching the end, but no longer
accepts that direction. An absolute host request with coordinates
(199, 80) uses only the wheel's vertical coordinate and returns to
80 px. A separate raw wheel at a fixed offset still publishes row
labels but advertises neither scroll directions nor a position.
All three pinned variants and 10 focused native checks passed.

A looping wheel keeps both actions and reports unbounded extents.
A backward swipe across zero settles at logical item −2 and
reports wrapped selection 3; the forward swipe returns to logical
item 0 and reports selection 0. The retained accessibility node
does not change when the index wraps.

The adjacent [pinned projection probe](reference-probes/test/wheel_loop_projected_origin_test.dart)
also backfills the geometric check at offsets 0 and ±1000. The
preceding row's transformed top-left is approximately (210.1374,
154.3476), while its projected bounding rectangle begins at
(200.2595, 154.3476). The old native regression expected its flat
layout coordinate (200, 150). The corrected regression compares
both public queries to the real projection and verifies that
the same centered label is still centered after wrapping. The
pinned accessibility and projection probes and 15 focused native
tests passed without changing production geometry.

Replacing live wheel physics with a no-user-scroll policy withdraws
both swipe actions without removing the node or blocking a direct
controller jump. A stale forward request leaves the wheel at 80 px.
A programmatic jump while disabled reaches 120 px; after re-enabling
the first accessibility swipe reaches 216 px on the same node.
Five pinned variants and four focused native checks passed.

An idle wheel at its final item rejects four stale accessibility
forward requests without scheduling a frame. Even when the test
delivers a frame after each request, the wheel's layout count,
paint count, accessibility revision, and 280 px offset never change.
Five focused wheel checks and the 12 native structural performance
checks passed.

### Shallow compound strokes before projection

A mounted 800 × 50 Placeholder, drawn flat at 1× and with the wheel's
2× magnification, isolates the compound outline from the cylindrical
camera. The old native 1× capture drew alpha 227 at (150,38) instead of
152. Tracing the actual triangle at that pixel found a single
over-opaque fringe, not multiple blended fragments. At a shallow
concave turn the four-pixel miter cap reduced one end of a long AA
strip to a fraction of its intended width. This changed interpolation
far from the turn.

For small compound line paths that are not minified or sheared, the
resolved stroke may extend a concave fringe miter by up to half the
length of the shorter adjacent edge. Convex tips, hairlines,
standalone spans, curves, and nonuniform transforms keep the existing
policy and cache behavior. The new policy does not add a paint
command, texture, or draw. Actual Vulkan and the pinned reference
agree on which pixels are drawn throughout both 800 × 110 captures.
The 580 false support decisions at 1× and 600 at 2× are gone, and
all six well-separated alpha samples now agree within one level.
Per-pixel alpha differences greater than one fell 2,945→1,292 at
1× and 3,034→1,368 at 2×.

Both original wheel captures retain identical extents and no missing
or extra opaque pixels. Their summed premultiplied absolute error fell
24.9% (magnified) and 19.2% (curved), and their maximum alpha deltas
fell from 175 to 116 and 174 to 114. More pixels differ slightly:
the counts above one level are 33,936 and 73,861, up from
32,605 and 69,436. The strict originals remain partial; neither
registration adds coverage credit.

The raw flat captures can be regenerated by setting
`INCULAR_WHEEL_FLAT_DIR` to the same existing directory for both
`run-reference-linux.sh probe wheel_unprojected_placeholder_test.dart`
and the single `compare_shallow_placeholder_strokes_before_a_wheel_projects_them`
test in the native `projective_wheel_original_images` target.

### Exactly horizontal projected stroke fringes

The isolated projected stroke's two long edges are horizontal after
projection. The pinned alpha is 128 in each of the two affected rows.
The previous direct WGPU path read 143 and 128 because the first
edge still used its unsnapped device height. The direct stroke now
snaps each long edge to the quarter-pixel scanline phase when both
projected edges are horizontal, not merely when the centerline is
horizontal. The affine path keeps its existing rule.

The native test now checks all 18 samples exactly, including the
transparent rows and a separate cropped capture. Its short-width
fallback remains unchanged. The pinned probe and all five focused
projective WGPU checks passed. The compound wheel originals still
use the general path; this authored regression adds no credit.

### Compound outline isolated from the wheel

A paired authored capture draws a 2px stroke of one rectangle and two
open diagonal contours, first flat and then under a projective transform.
It compares actual 64×48 transparent captures, with no widget backgrounds,
text, or golden masks. Measured alpha differences on pinned Flutter and
the native Vulkan backend:

| Placement | Exact of 3,072 | Transparent vs visible | Difference greater than 1 |
| --- | ---: | ---: | ---: |
| Flat | 2,864 | 9 | 208 |
| Projected | 2,758 | 21 | 306 |

The flat straight edges agree at the sampled integer-aligned controls, but
the flat diagonal fringe at (37, 18) is Flutter 81 versus Incular 112.
After projection, the horizontal upper fringe at (19, 16) is 192 versus
214, and the lower fringe at x=31 is [128, 64] versus [93, 22]. A projected
diagonal fringe at (22, 25) is visible in Flutter (18) but absent in
Incular. Both engines preserve the tested clear pockets and opaque
controls. A projection-only change cannot account for the flat diagonal
difference; this probe does not mark either wheel original as matched.

Regenerate the raw captures by setting `INCULAR_PROJECTED_COMPOUND_DIR`
to an existing directory for both
`run-reference-linux.sh probe projected_compound_stroke_test.dart` and
the single `compound_stroke_readback_preserves_contours_under_perspective`
test in the native `projective_group_readback` target.

### One diagonal stroke matches its filled outline

On pinned Flutter, a single opaque 2px butt-capped line has the
same pixels as its geometrically expanded filled quadrilateral,
both flat and projected. Incular's standalone filled outline also
matched the pinned results, but its stroke did not. The old stroke
differed at 120 flat pixels and 73 projected pixels, including 11
projected visible-versus-transparent disagreements.

For this eligible two-point opaque stroke, wgpu now sends the four
stroke corners through existing bounded device-space convex coverage.
Perspective projects the corners before coverage and no longer
resamples the offscreen source for this case. The optimization reuses
the unit quad without constructing a path or an offscreen texture.
Complex contours, hairlines, other caps, translucent strokes and
unusable projected quads keep their existing paths.

Each 64×48 native stroke now matches every pinned RGBA pixel for
this fixture, in both placements. Reversing the native endpoints
still matches the filled outline byte for byte. The test also checks
that both projected strokes drew directly. The compound outline and
the original wheel goldens were not made exact by this change.

Regenerate the reference and native captures by setting
`INCULAR_DIAGONAL_STROKE_DIR` to the same existing directory for
`run-reference-linux.sh probe diagonal_stroke_outline_test.dart` and
`diagonal_butt_stroke_and_geometric_outline_readback` in the native
`projective_group_readback` target. This is authored evidence and
adds no paired original.

The same isolated diagonal fixture now also verifies a genuine 2× capture
(128×96), not an upscaled 1× raster. All 12,288 pixels match the pinned
Flutter stroke in each placement. Exact physical edge samples and reversed
endpoints are checked at both device scales. The two full native wheel
captures were also replayed and are byte-identical to the prior native
checkpoint; they still differ from their pinned originals.

Reflecting the slope (not just reversing the same endpoints) supplies
another 30,720 pixels. All flat and 1× projected pixels match. The 2×
projected capture differs at exactly one pixel, (25, 60): Flutter
alpha 91 versus wgpu 88. Both engines still agree exactly about which
pixels receive ink in every isolated capture. The known three-level
difference is not rounded away or treated as an exact match. The
separate 12 structural runtime performance checks all passed.

The remaining pixel touches the lowest corner of the projected
quadrilateral. The two rounded scanline crossings ended 1/16 px out
of order at that single tip. The existing convex scan conversion
already closes such an interval for triangles. It now also closes
it for a quadrilateral with one distinctly lowest vertex, keeping
flat bottoms and all larger contours on the previous path. Alpha
at (25, 60) is now exactly 91; all 61,440 isolated RGBA pixels
match at both slopes, placements and device scales. This correction
does not route any compound outline differently.

### A compound stroke cannot use the same outline shortcut

On pinned Flutter, the compound path was drawn as the original stroke
and as two mathematically equivalent filled descriptions. The first
uses a Boolean union; the second keeps the full intersecting segments
with nonzero winding, including the reversed inner rectangle. Both
retain the tested opaque crossing and leave the exterior transparent.

| Filled description | Flat differing pixels | Projected differing pixels |
| --- | ---: | ---: |
| Boolean union | 227 | 152 |
| Untrimmed nonzero contours | 0 | 22 |

At projected (38, 28), Flutter's stroke is transparent while its
untrimmed fill has alpha 9. The flat Boolean union adds a pixel with
alpha 5 at (17, 11) that the stroke leaves transparent. This rules out
blindly expanding and unioning compound paths before applying the
single-quad shortcut. The native fallback stays unchanged. Pinned
`compound_stroke_union_test.dart` asserts the observed differences;
set `INCULAR_COMPOUND_UNION_DIR` to save the six raw captures. No
original coverage credit is added.

Drawing the rectangle and both diagonals in three separate Flutter
stroke calls also fails the control. Against the single compound
draw, 85 flat pixels and 153 projected pixels differ. The projected
crossing control at (16, 17) changes from opaque (255) to alpha 251.
The differences are not confined to intersections: 67 flat and 102
projected differences fall more than three device pixels from the
four corner points and central crossing. Splitting a compound draw
into three individually accurate stroke draws would therefore change
its appearance, even before considering performance.

Preprojecting the entire nonzero fill path with `Path.transform` and
drawing it untransformed produces exactly the same 3,072 pixels as
projecting the fill through the canvas matrix. Both fills differ from
the projected stroke at those same 22 pixels. Placement of the transform
alone is therefore not the cause of the difference between the filled
contours and the actual stroke.
