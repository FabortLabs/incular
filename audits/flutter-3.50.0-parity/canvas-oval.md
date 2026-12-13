# Complete Canvas ovals and circles

The pinned Flutter 3.50.0 probe and a required wgpu Vulkan test passed.
These are authored engine-API comparisons, not original registration
credit.

- A regular ellipse or circle fills its center; an ordinary 4 px
  stroke paints only its perimeter. Inside and outside alpha samples
  use explicit coverage thresholds, not whole-frame byte parity
  between rasterizers.
- Reversing a supplied oval side renders the same pixels as sorted
  bounds in each implementation. A circle and the equal-size oval
  likewise produce identical within-renderer frames in the fixtures.
- A single collapsed axis produces no fill and a flat stroke. The
  tested 34 px horizontal and 24 px vertical lines occupy exactly
  136 and 96 pixels at 4 px thickness. A collapsed point and circles
  with zero or negative radii paint nothing even when stroked.

Canvas draws these through its retained path and line operations.
The stroked-ellipse controls cover a regular stroke width; they
do not establish parity for all very wide strokes or fringe pixels.
