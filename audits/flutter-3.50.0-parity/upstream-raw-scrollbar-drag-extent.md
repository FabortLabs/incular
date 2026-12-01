# RawScrollbar drag with changing content extent

Pinned Flutter 3.50.0 originals at
`packages/flutter/test/widgets/scrollbar_test.dart:2664,2709,2778`
passed. The
[native tests](../../crates/incular-runtime/tests/flutter350_raw_scrollbar_input.rs)
exercise actual pointer routing, scroll physics, lazy layout, and the
paint commands in the same 800 by 600 px viewport.

- A visible six-pixel thumb remains painted with never-scrollable
  physics. A ten-pixel thumb drag and a track tap leave offset zero.
  An explicit controller command remains independent of user physics.
- A 100-row variable list starts with ten 100 px rows followed by
  ninety 500 px rows. After two 100 px pointer moves the thumb paints
  at x=794, y=200 with a six-by-eighteen-pixel rectangle. The content
  offset exceeds one-third of the full 46,000 px content size.
- Reversing the two row sizes makes the sampled scroll range shrink
  during the same drag. The first move exceeds 46,000/6 and the next
  forward move still advances instead of jumping backward.

The grid-independent sliver extent index previously treated its
provisional end as authoritative even when the controller was seeking
inside the most recently advertised range. It now seeds the lookup
with the measured sample only when that near-tail fallback is needed.
The scrollbar converts the entire finger displacement using the
current track scale, falling back to the latest increment when a scale
change would move content against the gesture. The thumb's paint
origin uses a double-precision intermediate and narrows once so the
existing exact ten-pixel placements do not become 9.999999 pixels.

## Release momentum by platform and axis

Pinned :2884 and :3032 passed for Android, iOS, Linux, macOS,
Windows and Fuchsia. Mounted Incular tests repeat a 500 px/s thumb
drag with the 1,000 px list, in both axes, in both reverse modes and
from each logical end. The final direct gesture displacement is
100 content pixels. The four desktop-policy variants stop there;
Android and iOS continue in the same logical direction after release.

Mobile velocity uses the real pointer sample history, without
multiplying by the track-to-content scale. The drag's activity stays
open through the same viewport ballistic driver, with no idle/restart
between thumb release and inertia. A desktop release completes it
immediately; cancel does not create release momentum. Existing
bounce-back and cursor coverage remains green.
