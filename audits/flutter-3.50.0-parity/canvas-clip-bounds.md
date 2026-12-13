# Canvas clip inspection

Five authored probes ran on pinned Flutter 3.50.0. The native clip
queries recover the active bounds after transform/clip/layer restores
without recording additional draws. Hard clips preserve fractional
bounds, antialiased intersections round their projected bounds
outward, and a bounded save layer narrows the estimate only inside the
layer. Path holes are intentionally conservative: two disjoint paths
can overlap by bounding box. Singular transforms leave destination
bounds intact but return an empty local estimate.

Flutter's antialiased difference clip with a removed strip ending at
x=5.75 reports a bound starting at x=6, but its actual x=5 sample still
has alpha 64. At x=5.25 both query x=5 and paint alpha 191. Incular's
estimate starts at x=5 in both cases, so using it for culling cannot
discard a partially covered pixel. Required wgpu Vulkan readback
checks those two actual fringe alpha values within one byte and the
adjacent fully clear and fully covered pixels exactly. This is an
intentional difference in the estimate, not a renderer change.

The optional culling hint is for queries, not a drawing clip.
The direct rounded-rect and path clips do not add save levels;
path clips preserve the path's own fill rule. Six focused Rust tests
and nine required Vulkan tests passed. The authored probes add no
original registration credit.
