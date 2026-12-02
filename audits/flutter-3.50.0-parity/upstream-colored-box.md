# ColoredBox paint, zero size, and edge coverage

Pinned source: `widgets/basic.dart`, `_RenderColoredBox`, and
`widgets/basic_test.dart` (1105, 1124, 1150, 1163, 1179, 1187, 1196, 1944).
These eight registrations verify painting and render configuration:

- A childless ColoredBox takes the incoming minimum without creating a
  placeholder child. When either extent is zero it emits no filled
  rectangle. The child's painter still runs when a child exists.
- Positive area emits one exact solid rectangle before the child, with
  no border and the same child paint origin. A transparent color still
  emits a paint operation and claims its half-open hit-test bounds.
- Reports its own color and type. Antialiasing defaults to true; changing
  it on a retained box repaints without changing size or re-laying out.
- Wgpu's unaliased mode uses a direct rectangle for translation and an
  affine quad with full coverage and no fringe for nontranslation.
  Ordinary antialiased rects keep the existing rendering paths.

The old ColoredBox lowered to a DecoratedBox with a synthetic child when
empty, emitted a rounded-rectangle primitive even at zero size, and had
no antialiasing setting. Native integration:
`incular-runtime --test flutter350_colored_box`. The separate Flutter
golden registration at 1209 remains open; command, hit-test, and mesh
checks are not a cross-renderer framebuffer comparison.

Nine native integration tests, seven preview tests, the targeted basic
builder contract, four FittedBox and four Hero integration tests, and
the single pure wgpu hard-edge mesh test passed. The driver-independent
wgpu library check also passed. No workspace test was run.

## Scaled and tilted ColoredBox pixels

The original `widgets/basic_test.dart:1209` ran under pinned Flutter
3.50.0. The committed 678 × 200 PNG was produced by that unchanged
test in a scratch checkout, then the original passed against that
capture. The native matched scene uses the embedded Flutter test font
and real WGPU RGBA readback at ratio 1.

Both engines paint the same nontransparent pixel footprint in every
row, and keep the same opaque orange gap mask around the labelled
boxes. The first scaled row antialiases the same 1,432 partially
covered pixel locations; the explicitly hard second row has none.
The latter's 2,379 differing pixels are all grey/white/black glyph
pixels, not changes in the box edge or orange gaps. The two rotated
hard-edge boxes are byte-for-byte exact, including the one scaled
by 1.2. The tilted default-antialiased blue box has the same outer
footprint and opaque blue center.

The full frame is a **paired difference**, not a pixel-exact match:
WGPU SwiftShader differs at 5,299 pixels in the first row (glyphs and
edge quantization), 2,379 in the hard row (glyphs), and 254 in the
tilted AA blue box. Flutter reports 252 partial-alpha pixels in that
box; WGPU reports 264, all on the same silhouette. For example at
(252, 117) Flutter alpha is 11 and WGPU alpha is 7. Neither hard-edge
rotation differs. The tests assert these structural coverage
properties and byte-exact hard rotations directly; no rendering
backend or production code changed.

## Translucent golden control

The original `basic_test.dart:1402` produced a uniform 800 × 600
capture from a childless neutral Container with ARGB `#AFF61145`.
The unchanged original passed against the regenerated output. Pinned
Flutter encodes each straight-RGBA pixel as `[246, 17, 68, 175]`
after storing premultiplied color and reading it back. WGPU matches
all 480,000 pixels byte-for-byte, including that one-byte blue-channel
rounding rather than the source byte 69.

This compares the actual image assertion, not Flutter Gold's hosted
approval infrastructure. Both focused WGPU color-box tests passed.
