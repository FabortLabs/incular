# A viewport can move without laying out its parent

Original: `rendering/slivers_layout_test.dart:24` at the pinned Flutter
framework revision. The unchanged Linux test passed. Flutter watches the
parent's real layout callback, replaces a 400-high sliver box with a
300-high one, tests fixed offsets +20 and −20, moves the anchor 20 pixels
from the leading edge, then reverses the viewport.

The native test mounts a keyed viewport under a tight 800×600 layout
delegate and reads the inspected child's world-space center after each
update. It uses an attached controller with paused frame time rather than
Flutter's synthetic `ViewportOffset.fixed`. Every center has x=400.

| Change | Flutter y | Incular before fix |
| --- | ---: | ---: |
| Initial 400-high box | 200 | 200 |
| Replace with 300-high box | 150 | 150 |
| Move to +20 | 130 | 130 |
| Move to −20 | 170 | 170 |
| Set anchor to 20/600 | 190 | 170 |
| Reverse axis | 410 | 430 |

Changing the anchor alters the measured content extent from 300 to 320
but leaves both scroll bounds at zero. Publication formerly clamped the
out-of-range offset to zero just because content extent changed. For an
already active overscroll, the fix distinguishes content extent from the
actual scroll bounds and lets the existing spring settle it instead. The
lower-level regression also verifies that the content change publishes a
metrics notification, not an artificial scroll update.

Before the second fix Incular also called its parent layout delegate on
all six passes, versus just the initial pass in Flutter. A mounted
expanding viewport with retained tight constraints now queues its own
layout instead of dirtying the parent. Root constraint changes still run
first, and isolated layout is ordered parent-first. Dirtied parked rows
stay out of layout until they return: a native nested keep-alive test
holds a row's old 300-pixel geometry offscreen, then updates it to 180
pixels on return with the same viewport identity.

The native tests now match all six original centers and the full
`[1, 1, 1, 1, 1, 1]` parent layout trace. The registration is paired
on that observable behavior. This does not assert a public fixed-offset
constructor: the native test controls application time to isolate each
layout from ballistic advancement. Ninety-three focused runtime tests
passed across the boundary, clips, nested scrolling, layout builders,
retention and geometry.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream \
  rendering/slivers_layout_test.dart 'RenderViewport basic test - impact of layout'
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_viewport_relayout_boundary -- --test-threads=1
cargo test --locked --offline -j1 -p incular-scroll \
  --test jump_and_pages -- --test-threads=1
```
