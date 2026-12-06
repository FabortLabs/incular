# InteractiveViewer pointer signals

## Mouse wheel and trackpad scroll

Six selected originals from `widgets/interactive_viewer_test.dart`
verify mouse-wheel zoom and its disabled state, callback coordinate
spaces and zero end velocity, default discrete trackpad panning,
opt-in discrete trackpad zoom, and opt-in pan/zoom stream scaling.

The retained runtime tests replay engine packets with a 2× device
pixel ratio and assert the logical event, originating device, focal
point and controller transform. After the mouse reaches 2.5× at
translation (-150, -150), a trackpad scroll of (100, -25) retains
scale and moves the scene to (-250, -125). Horizontal-only default
trackpad scroll pans; horizontal-only opt-in zoom does nothing.
The opt-in stream returns 1.4993025 for -81px vertical pan and
does not add another scale increment when only its horizontal
component changes. An opt-in discrete -138px scroll yields
1.9937155 at approximately (-99.37155, -99.37155).

Previously the retained route labeled every discrete engine
scroll a mouse wheel, and InteractiveViewer would drop a
trackpad packet if it retained that identity. The new route
preserves the pointer kind and event time. Trackpad translation
uses the locally projected scroll vector, without changing the
global scroll read by listeners or the Shift behavior for mice.
Focused packet and independent signal-projection controls passed.
These are framework input replays, not live trackpad hardware.

## Discrete scale and anchored wheel zoom

Three more pinned originals pass: :1579 discrete pointer scale,
:874 equal forward/backward mouse scroll, and :906 reading the
scene point from interaction callbacks. Native runtime replay
red-tested the previously dropped scale signal (1.0 instead of
1.5), then confirmed three sequential factors of 1.5 accumulate
to 1.5, 2.25, and the configured cap of 2.5. Invalid factors
cannot alter the transform. Discrete scale is delivered to the
pointer-signal listeners directly; it is not a wheel event or a
synthetic pan/zoom stream.

Equal positive and negative wheel deltas restore the starting
scale in the wide-range scene. An off-center wheel callback at
local (80,80) gives the matching global location and the
transform keeps scene point (80,80) under that same pointer.

## Finite and unbounded touch boundaries

Twelve pinned originals in :29–532 pair with mounted touch
packet traces: the exact-fit boundary, a 10px margin, no boundary
and the nine free/aligned/horizontal/vertical pan scenarios.
An all-infinite margin now means no rectangle is used; a pan
does not try to construct an impossible infinite Size. Both
unbounded native probes previously panicked at that boundary.

The no-boundary viewer pans in both directions and pinches down
to 0.8. A flush child cannot pan until enlarged. A 10px margin
stops a 20px drag at (-10,-10) and limits the pinch-out scene
size to the 200/220 scale. The aligned 45-degree drag selects
vertical, and explicit horizontal/vertical axes reject the
opposite motion. The prior scroll and zoom anchor cases remain
green in the same native target.

## Viewport-aware builder, clip retention and resize

The pinned originals at :1091, :1279, :1309 and :1386 passed.
The builder receives all four viewport corners after inverse
scene transformation and supports lazily producing its child.
A 15px drag changes the visible keyed rows from indices 0–5
to 1–6. The retained layout verifies the exact colors and
preserves all ten row identities. Swapping the controller
detaches the old one; changing the active controller and window
size updates the next layout's scene coordinates.

ClipRect stays mounted for both Clip.none and the default
hard-edge mode. Only the viewport builder executes in response
to size constraints. The fixed-child variant's internal reactive
wrapper reads its already mounted child for intrinsic sizing;
the test measures a 200px intrinsic width without executing
a speculative builder. A fixed tight viewer also stays at its
identity transform when dragged before and after resizing.

## Scene-space geometry and empty layout

All 16 pinned segment/quad geometry registrations and the
zero-area mount registration (:1764–1970) passed. Native tests
exercise the real public scene geometry used with builder
viewports: immutable clamped segment projection, ordered
axis-aligned bounds under rotation, inclusive inside/edge
tests, and closest points for both aligned and tilted viewports.
The rotated and skewed test coordinates use the original
Flutter expectations. Added controls cover a zero-length
segment and a collapsed quad. The mounted zero-area viewer
keeps a zero layout size without crashing.

## Alignment pivot and wheel sensitivity

Pinned :1408 and :1483 pass. The center pivot is retained as
an alignment policy instead of prematurely converting it to an
origin from the old child size. A 2× initial transform pivots
correctly on the first frame and again after the viewport shrinks.
The native wheel check reuses the controller across scale factors
200, 100 and 400. The same ±30px wheel input changes zoom
most at 100 and least at 400, preserving Flutter's scale cap.

## Overflow origin, disabled gestures, and arena transitions

All seven targeted registrations passed on pinned Flutter, including
both touch and all three mouse platform variants. An unconstrained
2000×2000 child in the 800×600 viewport previously began at
(-600,-700) even at identity. Flutter puts the overflow box at
top-left. The mounted native reproduction now starts at (0,0), refuses
pan past the starting edges, ignores disabled zoom and rotation
gestures, and accepts the inward (-20,-20) pan (:120).

A zero-area unconstrained child stays at identity after a drag. Dart
reports a debug assertion for that drag; native treats it as a safe
no-op (:188, paired mismatch). When the child instead has a 200×200
size and both zoom limits are 1, a pinch has no effect even though
the viewport is larger than the scene boundary (:1174).

The same no-transform scenario still delivers start/update/end
callbacks for a bounded touch or mouse drag, disabled pinch, and
disabled wheel zoom (:955/:1027). A single contact first pans 5px
diagonally then zooms when a second finger joins (:1133). A parent tap
recognizer prevents a small pinch from claiming the gesture; a larger
pinch's first update is at 1× and subsequent updates grow the scene
instead of jumping at recognition (:1211).

## Fling, pinch centering, and inertia lifetime

All six remaining InteractiveViewer originals passed, and the native
tests replay their fling input with 51 positions, reference timestamps,
and the original frame intervals. Diagonal pan release starts at
(20,15). Ten milliseconds later it reaches (24.81931,18.61448);
at 70ms x has stopped at 50 but y is still 37.64740. At 100ms y
continues to 45.45772. The additional pinned
`interactive_viewer_oblique_inertia_test.dart` probe resolves the
strict 120ms y inequality in :566: Flutter's y was
49.999999999787256 before rounding, so it and the native exact 50
represent the same position in Incular's retained coordinate type.

A corner pinch recenters equally on both axes with free and aligned
panning and keeps the secondary pinch focal point within 1px
(:620/:702). The original default versus 0.01 friction setting changes
where the 100px/s fling stops (:1492). For a 3000px/s trackpad fling,
the zoom matches 1.6487213 on release, 1.7966838 at 80ms, and
1.998451 when settled, unchanged ten seconds later (:1700).

:1739 now pairs on its measured allocation lifetime contract. The
unchanged Flutter original counts CurvedAnimation events during ten
3000 px/s touch flings. Incular's native observer sees one controller
allocated at mount, no further controller allocations during ten
flings (including a live configuration update), and exactly one
disposal when the mounted view is removed during another fling. The
controller identity and its single mounted ticker stay fixed until
then. The native curve is a value evaluated by that controller, not a
separately allocated CurvedAnimation object.

### Preserve zoom and inertia when a viewer rebuilds

Two authored pinned probes passed. A 200 × 200 viewer zooms its internally
owned viewport to about 121.30613 × 121.30613 in scene coordinates. Changing
only `panEnabled` leaves that zoom and focal point unchanged. A separate
viewer starts a 3000 px/s touch fling, changes only its wheel `scaleFactor`,
and keeps moving in the same direction after the rebuild without a second
gesture. It settles and stays still ten seconds later.

Incular's pre-fix tests reproduced both failures: the first viewport jumped
back to 200 × 200 and the second stopped at release. The viewer now owns its
transform, gesture state and inertia at the mounted element rather than
allocating them every time a descriptor is converted. A controller change
still detaches the old dependency, and normal transform ticks rebuild only
the viewer content, not the gesture detector. The same mounted inertia
controller is disposed on removal, even if an inspector holds a clone.

All 40 focused native tests passed, including exact in-flight clock checks,
viewport resize, controller replacement, gesture defaults and disposal.
The two authored rebuild cases are separate from the upstream denominator.

### Two mounts of one descriptor

A single viewer descriptor can be used in two 200 × 200 viewports without
sharing an internally owned transform. The pinned Flutter test reads the
transformed child rectangles; the mounted native test reads the same
paint-transform scales. A wheel event zooms only the left mount to
1.6487213; a second event zooms only the right mount to its 2.5 limit.
Removing the left mount preserves the right one's scale and pointer
handling. Its next wheel event lowers the scale to 1.5163267.
Both authored probes passed; there is no original registration credit.
