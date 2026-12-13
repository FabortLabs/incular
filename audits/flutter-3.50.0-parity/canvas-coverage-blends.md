# Canvas DstOver, SrcAtop, and Xor

The authored Flutter 3.50.0 fixture and five focused Vulkan/wgpu tests
passed. This is supplemental canvas coverage, not framework registration
credit.

The same translucent triangle is painted over translucent and
opaque backdrops. DstOver places it behind existing pixels; SrcAtop
retains destination alpha while replacing color in the covered area;
Xor removes overlap. Background samples outside the triangle, including
its bounding-box corners, remain unchanged. The tested premultiplied
interior and diagonal-edge samples are within one channel level of
pinned Flutter. The same edge coverage is reproduced with a rectangular
soft clip over a full draw.

The path shader applies source color filtering first, then path and
clip coverage, then premultiplies before the fixed-function blend.
Normal source-over paths still use their original pipeline. No new
destination texture pass or renderer substitution is introduced.
