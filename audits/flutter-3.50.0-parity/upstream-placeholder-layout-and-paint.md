# Placeholder sizing, paint, and child

### Bounded axes and a real child

The pinned `widgets/placeholder_test.dart` fixtures cover fill at the
800×600 viewport, fill inside Center, fallback only on each unbounded
axis of a positioned child, independently customized 200×300 fallbacks,
paint defaults and overrides, a mounted text child, and zero-area layout.
Native counterparts use mounted widgets and assert bounds and actual
stroke commands, including the default blue-grey and 2 logical pixels,
the green override, and the 10 logical pixel override.

Before the fix an Incular placeholder inside a Center measured 400×400
despite room for 800×600. This widget now follows Flutter's LimitedBox
around CustomPaint: the fallback applies only to an unbounded axis, and
empty paint otherwise takes the largest finite size. An optional child
determines the box's size under those constraints; the default color
and stroke and the two diagonals do not change.

### Child hits and layout updates

In both authored pinned tests the outline alone never takes a hit; an
underlying button can receive a tap, and a 20×30 interactive child remains
both 20×30 and tappable when wrapped. Native tests use actual gesture
routing, not a simulation of the hit outcome. Making the painter itself
transparent, rather than disabling the entire widget subtree, preserves
the child's routing.

The pinned `rendering/repaint_boundary_2_test.dart:9` switches an outer
box from loose viewport limits to tight 100×100 constraints and rebuilds
two placeholders with 10×10 bounds rather than 20×20. The native fixture
flushes both layouts and paint, verifies what constraints the builder
received, and checks both current outline sizes on both frames.

### Hairline and subpixel outline widths

The separately authored pinned `placeholder_hairline_test.dart` accepts
both stroke width 0 (one device-pixel hairline) and 0.03125 logical pixels.
Before the fix Incular's fluent and typed setters clamped widths to 0.1.
Both now pass the exact supplied finite nonnegative width to the paint
command. Width 0 selects the existing wgpu device-hairline path; this
comparison checks the emitted command, not new GPU readback. It does
not count as an original registration.

### Diagonal coverage far from stroke intersections

The authored `placeholder_diagonal_stroke_coverage_test.dart` compares
the same diagonal in a single path and in the exact compound outline
used by Placeholder. Across the 49-pixel interior sample the pinned
engine changes alpha by at most six levels. For example, two partial
edge texels are 159 and 165 in the full placeholder. On Vulkan the
original Incular implementation made both fully opaque. An intersection
vertex inherited interpolated normals from unrelated source contours,
which moved the core triangles well beyond the affected crossing.

The stroke tessellator now finds the exposed edges of the actual
nonzero-winding fill and centers the antialiasing fringe on those
edges. This keeps the old paths for simple meshes and device hairlines.
The mounted Vulkan regression sees no more than two levels of alpha
difference between the isolated and crossed shapes in that sample;
the two selected texels are 153 and 151. Other tested Flutter samples
also stay within 16 levels. This fixes the remote effect of crossing
edges; it does not make the linear wgpu fringe identical to Flutter's
coverage. The authored test adds no original registration credit.
