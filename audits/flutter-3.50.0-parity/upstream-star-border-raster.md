# Star and polygon raster parity

## Basic geometry and parameter scenes

The original pinned `painting/star_border_test.dart:112,117,166`
registrations executed. The Flutter runner skipped their stored
Skia Gold comparisons because this environment is not configured
for goldctl, so these originals are tracked as partial, not paired.

The authored `star_border_raster_test.dart` renders all forty original
parameter scenes using the pinned Flutter engine. The declared 200×100
box is constrained by the same 800×600 root as the originals. Its
compressed, regenerated coverage fixture records real readback
pixels, not path names or API presence. The native test mounts the
same shapes, paints via the production Vulkan wgpu renderer, and
reads every pixel from the retained repaint boundary.

The comparison requires exact opaque red/black across stable interiors
and exact clear further than two pixels from the reference ink. A
sharp tip in the second antialias pixel may have at most half alpha.
Only the physical surface edge allows a two-unit alpha rounding
difference with identical opaque RGB. Thin red strokes have to match
in both directions within one pixel; None-style borders cannot create
red support. These limits preserve the shape's interior, continuity,
and actual color, without forcing Skia's exact antialias kernel on wgpu.

Before the fix all four drawn sharp-star stroke variants were dropped
at tessellation; the ten-pixel stroke alone had 13,377 mismatching
stable pixels. Zero-rounding corner conics had all three points
coincident. Expanding them into cubics introduced tiny loops in the
stroke path. The generator now emits just the adjacent straight
edges for those joins, without omitting actual rounded corners.
All eight visible border variants produce a mesh and all forty
raster scenes pass. The non-Vulkan outline test also guards the
straight versus genuinely rounded path structure.
