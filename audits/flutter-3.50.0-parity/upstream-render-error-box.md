# Rendering: ErrorWidget fallback paint

The unchanged pinned `rendering/error_test.dart:13` passed. The native
fallback no longer centers an ordinary Text widget that depends on the
ancestor's directionality. It fills the available box and draws its own
left-to-right diagnostic paragraph, even with no theme or directionality.

The mounted tests verify the actual background, first glyph positions,
and exact dimensions against Flutter's defaults: effective paragraph
offsets of (64, 96), (0, 96), and (64, 0) for ordinary, narrow and short
boxes. At the strict horizontal threshold, width 328 keeps the text
flush; 329 applies the inset. A mounted per-widget override changes
minimum width and background on the next paint. An empty message paints
only the backdrop, and an unbounded layout has a finite 100,000 px limit.

The initial pass covered the error widget's actual paint and options.
The two native rendering tests and one application-shell control passed.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream rendering/error_test.dart \
  'test draw error paragraph'
cargo test --locked --offline -j1 -p incular-widgets \
  --test flutter350_render_error_box -- --test-threads=1
cargo test --locked --offline -j1 -p incular-widgets --test app_shell \
  view_controller_and_anchor_own_metrics_lifecycle_and_auxiliary_disposal -- --exact --test-threads=1
```


## Automatic fallback after a real build failure

The unchanged Flutter original passed again. An actual mounted Incular
Builder panics with the same message; the automatic fallback paints
a 100 × 600 background with glyph inset (0, 96). The same failed
subtree is then given an 800 × 100 box. Its actual fallback paints
the new size at inset (64, 0) without reporting the error again,
even though the centered position of the box changes. Keying the
parent replaces the failed subtree and reports the message exactly
once more. A settled repaint reports nothing. The native runtime
control also confirms that the visible fallback does not steal the
neighboring editor's focus or selection.

This is paired with a style API difference. The native mounted
control changes minimum width and background through per-widget
settings; it does not emulate Flutter's process-wide mutable
RenderErrorBox settings. The exact pinned case and four focused
native checks passed.
