# Canvas point, line-pair, and polygon modes

The authored Flutter 3.50.0 fixture and seven focused wgpu Vulkan
tests passed. These are supplemental canvas API cases, not framework
registration credit.

- Lines consume consecutive pairs and ignore an unmatched last point.
  Polygon mode draws each adjacent segment independently, never
  joining the two ends. With alpha 96, overlapping segment samples
  reach 156 in both implementations; collapsing the path into a
  single filled stroke would incorrectly paint those samples once.
- The API uses stroke settings regardless of the paint's fill style.
  In point mode both butt and square caps make square marks. A
  zero-length line with butt caps draws nothing, while a round or
  square cap leaves its corresponding mark. The round-corner fringe
  is checked with an alpha bound, not claimed bit-identical.
- A solid square hairline covers one physical pixel's area. The old
  path-fringe fallback produced alpha 48 instead of 24 at all four
  quarter-covered samples. The existing analytic rectangular shader
  now produces 24 at 1× and 2×, and produces a single alpha-96 pixel
  for a center-aligned mark. All cap settings use that same square
  stamp at width zero: at (10.25,10.25) the four alphas are 6, 18,
  18, and 54. Coincident width-zero line pairs and polygon segments
  draw nothing under any cap. Non-solid hairline fringe parity is
  not established by this fixture.

No renderer substitution or workspace-wide test was used.
