# Canvas oval arcs

Pinned Flutter 3.50.0 and an actual required wgpu Vulkan readback cover
nine paint cases: chord-filled versus center-filled quarters, stroked
open and closed quarters, full-turn strokes with and without a radial
edge, zero-sweep fill/stroke, and a very wide stroke.

The smallest observable distinction is intentional: filling a non-center
arc has an implicit chord; stroking it must not draw that chord. The
center variant includes both radii. A full-turn non-center stroke draws
a closed oval; with a center it also draws the radial seam. A stroke
wider than both oval axes produces the reference's expanded filled
sector. Zero sweep produces a wholly transparent frame. Drawing uses
the existing retained path commands and renderer, not another backend.

These are representative coverage samples: each foreground probe has
alpha at least 180, each clear probe at most 20. Default edge
antialiasing was enabled on both sides. An exploratory hard-edge
reference versus antialiased wgpu control saw alpha 0 versus 26 at
(49,31) on the stroked quarter; it is not used as a matching sample.
No claim of whole-frame byte equivalence or new upstream registration
credit is made.
