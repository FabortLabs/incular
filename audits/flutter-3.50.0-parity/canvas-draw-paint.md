# Canvas.drawPaint separates clip coverage from shader coordinates

Four authored Flutter 3.50.0 comparisons inspect 16×12 pictures:

- A linear gradient fills the already established clip regardless of
  stroke style or width. Translating the canvas shifts the gradient
  but not the clip. A quarter-turn changes its direction.
- Applying a green SourceIn color filter to the opaque gradient,
  then using Source to replace the destination, paints exactly the
  filtered color in the clip and leaves every exterior pixel alone.
- A zero horizontal scale makes the shader undisplayable. The pixels
  already painted behind it do not disappear.

The wgpu path uses the color-fill command for a solid paint. For a
shader, it finds the finite target coverage in shader coordinates
and keeps the quad's own edge outside the effective clip. The simple
SourceOver gradient uses the ordinary analytic shader pipeline; a
color filter or another blend mode uses the same isolated layer
implementation as other Canvas drawing.

Required Vulkan readback verifies each scene. The filter, alpha and
outside/unchanged pixels are exact. Both translated and rotated
ramps are within one intensity unit of the analytical ramp, matching
the tolerance required for the pinned Flutter raster. This is not
a byte-for-byte assertion for the dithered gradient samples.
No original Flutter registration credit was added.
