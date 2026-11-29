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

The remaining performance assertion is deliberately separate and opt-in.
Flutter calls its parent layout once; Incular currently calls the native
parent delegate on all six passes. Tracking independent layout work
without replaying the parent is still open. This registration is only a
partial match and adds no paired credit.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream \
  rendering/slivers_layout_test.dart 'RenderViewport basic test - impact of layout'
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_viewport_relayout_boundary -- --test-threads=1
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_viewport_relayout_boundary -- --ignored --test-threads=1
cargo test --locked --offline -j1 -p incular-scroll \
  --test jump_and_pages -- --test-threads=1
```
