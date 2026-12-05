# Canvas.drawColor fills the current clip

Four authored probes passed on pinned Flutter 3.50.0. Each compares
the entire 16×12 picture, not just a point in the painted region:

- `drawColor` covers the destination even outside a picture recorder's
  cull hint.
- A translated clip stays in its established device position. A much
  larger translation before the color draw cannot move the fill.
  Restoring the scopes still puts the next ordinary rectangle in place.
- Transparent Source replacement and Clear respect the hard clip and
  clear the destination inside it, rather than treating zero source
  alpha as a no-op.
- Clearing through a half-pixel clip retains the pinned premultiplied
  RGBA `[0, 25, 51, 127]` at the boundary. The adjacent interior is
  transparent and the exterior stays unchanged.

Required Vulkan wgpu readback matches every pixel in all four
scenes. SourceOver and opaque Source can use the ordinary rectangle
batch; other modes use the existing clipped blend path. No substitute
renderer or finite rectangle in local canvas space is used.
The adjacent Porter–Duff readback, 19 CustomPaint semantics tests,
and eight CustomPaint behavior tests also passed. Other blend modes
are not certified by the four new probes. No original registration
credit was added.
