# Painting: LinearBorder edges

The pinned Flutter 3.50.0 edge fixtures compare all four paint regions
on a 100 × 100 rect, using the same translucent green. Both LTR and RTL
are tested, including all four boundary corners and the center on each
drawn edge, and the same five excluded points on the opposite edge.
Incular had the right extents but returned false at corners: its
filled contour was not explicitly closed. Closing the contour matches
Flutter's fill-boundary semantics without closing the zero-width
stroke or introducing an extra paint command.

Seven upstream registrations are paired: `:23` and `:28` defaults,
`:66` copy/equality/equal hashes, and `:117`, `:131`, `:145`, `:154`
drawn edges. Raw hash numbers are runtime-specific. `:73` and `:79` now
also pair. `lerp_shape_border` retains the shared outline allocation and
the default outline paints nothing. `LinearBorderEdge::lerp_ref` retains
the shared edge reference rather than copying it. Distinct equal edge
values still return owned data, and both APIs return no value for two
absent endpoints. Both exact originals and fourteen native cases passed.

Three authored Flutter controls confirm scaling clears selected edges,
a selected solid zero-width side is a hairline, and invalid relative
edge sizes assert in debug. Eight paired/extra Rust controls and 30
neighbor paint and outline checks passed. These path-containment tests
are geometry/command comparisons, not raster-image comparisons.

## Diagnostic string

The pinned original `LinearBorderEdge, LinearBorder toString()` passed on
Linux. The formatter distinguishes omitted edges from explicitly configured
zero-length edges, omits default edge fields, and lists start, end, top and
bottom in Flutter's order. It uses the same BorderSide diagnostic string as
other outlines. All nine focused LinearBorder tests passed, including
existing RTL geometry, zero-width hairline and no-ink checks. Four nearby
Stadium morph tests remained green. The original skips browser builds.

## Directional layout follows the painted start edge

A mounted 100 × 60 Container uses a black LinearBorder with an 8 px
start edge and an 8 px top edge. The pinned authored Flutter test
changes LTR → RTL → LTR without remounting the child. It measures a
92 × 52 child, with origins (8, 8) → (0, 8) → (8, 8) relative to the
container. Flutter's unresolved insets move only the start side.

Native formerly painted the start edge on the right in RTL but left
an 8 px gap on the left and let the child overlap the painted edge.
The border now returns unresolved directional geometry rather than
a prematurely resolved left inset. The mounted native test also
checks the actual black outline paths: they cover the active start
side, never cover the opposite side, and keep the top edge at the
same position. Child geometry and identity match the pin. The
authored reference and 21 focused native tests passed; no new
upstream registration is counted.

## Very short boxes keep signed edge coordinates

The authored pinned painter records each path before the next edge
reuses its Path. A 30 px box with 8 px top and bottom edges has a
signed remaining vertical span. At heights 10, 16 and 18, the
start edge respectively fills y=-6…0, draws a zero-width hairline
at y=0, and fills y=0…2. Its x bounds switch from 0…8 to 22…30
in RTL. Top and bottom paths remain at their own exact coordinates.

Native previously panicked at height 10 by putting a negative paint
span into a layout Size. The painter now keeps signed vertices
without relaxing layout constraints or clamping the Flutter path.
The authored reference and 20 focused native paint, clip and morph
checks passed. This is a path/command comparison, not raster output
or additional upstream registration credit.

See [tight-border pixels on WGPU](upstream-star-border-raster.md#tight-border-pixels-on-wgpu) for the separate live raster controls.

## Direction changes through a live interpolated decoration

An authored Flutter 3.50.0 probe paints a real ShapeDecoration midpoint
through its BoxPainter. The 2 px and 6 px outlines have opposing start
alignments and exchange a top edge for a bottom edge. At the midpoint
each of the three segments is exactly 4 px thick; nothing paints on the
logical end. The probe checks all 4,800 RGBA pixels per frame, including
the transparent background, with both endpoint orders and text directions.

The native comparison captures the same outlined decoration on the
retained widget tree using wgpu Vulkan. Switching LTR → RTL → LTR on the
same root mirrors both horizontal alignments and moves the start segment
without leaving ink from the last frame. This is an authored pixel
comparison; it does not add an original upstream registration.
