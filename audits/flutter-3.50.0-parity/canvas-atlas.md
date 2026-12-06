# Canvas atlas sprites

The pinned Linux Flutter 3.50.0 probe `canvas_atlas_test.dart` paints
a decoded multicolor atlas into eleven 20 × 16 images. The matching
WGPU captures use the public typed and raw Canvas methods. This is
authored coverage, not additional upstream registration credit.

- Three sprites use doubled scale, a quarter turn around a nonzero
  local anchor, and a fractional rotation and translation. Typed and
  packed transforms select the same source regions in painter order.
  Ordinary and hard-paint atlases have the same binary footprint on
  the pin. A conservative cull hint does not clip any sprite.
- Paint opacity is per sprite. The half-opacity atlas has alpha 128 in
  a lone sprite and 192 where two overlap, not 128 throughout an
  isolated atlas group.
- The sampled atlas texel is the source of the sprite blend, and the
  constant sprite color is its destination. `Src` ignores the sprite
  color. `SrcIn` keeps the texel hue and multiplies its alpha by the
  sprite alpha, before the global paint opacity: a lone tested sprite
  has alpha 64 and its tested overlap reaches 160. `Dst`, `Clear`, and
  the asymmetric `Overlay` have separate readbacks.
- The paint color filter runs after the sprite blend and paint opacity.
  The typed and packed tinted controls agree. WGPU evaluates the tint
  in its image shader and does not allocate an intermediate target.
- The raw input verifies each four-value group, the count of rectangles
  and optional packed ARGB colors, and each record's finite/ordered
  geometry before appending commands. Malformed input is a typed Rust
  error; no valid prefix is painted on failure. The optional cull
  rectangle is an optimization hint, not a clipping operation.

To regenerate the fixture, set `INCULAR_CANVAS_ATLAS_OUTPUT` to a writable
directory and run `run-reference-linux.sh probe canvas_atlas_test.dart`.
The probe writes `atlas.rgba` in the order above.

The Windows Vulkan and DX12 rechecks of Overlay (case 10) read `[136, 0, 0, 255]`
at (9, 3) and (9, 4), where the fixture has `[137, 0, 0, 255]`.
The same two bytes differ with the branch's original shaders. The
matching totals below describe the original Linux captures.

All 3,520 pixels match on both required Vulkan and GL adapters for
these fixtures. A real mounted CustomPaint also paints the tinted
texture hue and leaves every outside pixel clear. Eight focused
Vulkan shader/canvas cases, six GL cases, seventeen mounted and
neighboring widget checks, and the WebGPU WASM compile passed.

The Windows Overlay bytes now match. The filtered image pipeline emits
premultiplied output. Atlas draws round the final premultiplied result
before source-over, after the atlas blend, paint color filter, and
geometric coverage. All 3,520 pixels now match on Windows Vulkan and
DX12. A fresh Flutter 3.50.0 capture matches the fixture.
