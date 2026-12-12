# Render size and baseline diagnostics

The pinned Flutter service-extension checks
`foundation/service_extensions_test.dart:403` and `:482` pass through
the focused reference runner, which adjusts only the test-file-wide
teardown count. Both toggles default off. An enabled or disabled
change requests a frame; reading the value leaves scheduling alone.

Native size diagnostics draw one cyan 1px outline inset 0.5px on
each edge of the measured render box. Baseline diagnostics read the
real retained baseline and emit just the two 0.25px strokes,
ideographic yellow (0xFFFFD000) followed by alphabetic green
(0xFF00FF00). The pinned Flutter RenderParagraph reports the same
alphabetic metric for both policies, so the native probe asserts
both guides at the same measured y. A box without any real baseline
does not receive a bottom-edge fallback. The display-list tests check
the colors, ordering, full line endpoints, and inset outline sizes.

Toggling one runtime does not affect another and never invalidates
layout. Identical settings leave frame demand clear. Removing a
guide clears its retained diagnostic layer. Paragraph/effect layers
keep diagnostics after their own content rather than silently
dropping them when the child's clip or fade is reattached. Release
builds do not create the guides. The existing padding diagnostics
use the same outline helper without drawing a second outline when
both flags are enabled.

Eleven focused native tests pass, including the adjacent opacity,
padding and focus diagnostics. These are partial service-extension matches. Incular's controls
are typed and runtime-local, not the Dart VM extension name, string
response, global state, or extension-change events.

```sh
bash audits/flutter-3.50.0-parity/run-service-extension-reference-linux.sh \
  'Service extensions - debugPaintBaselinesEnabled' 'Service extensions - debugPaint'
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_debug_baselines --test flutter350_debug_opacity \
  --test flutter350_debug_padding_boxes --test flutter350_debug_focus_boxes -- --test-threads=1
```
