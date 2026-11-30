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

This is partial. It covers the error widget's actual paint and options,
not Flutter's automatic replacement after a Builder throws, nor the
process-wide mutable settings on an existing RenderErrorBox. The two
native rendering tests and one application-shell control passed.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream rendering/error_test.dart \
  'test draw error paragraph'
cargo test --locked --offline -j1 -p incular-widgets \
  --test flutter350_render_error_box -- --test-threads=1
cargo test --locked --offline -j1 -p incular-widgets --test app_shell \
  view_controller_and_anchor_own_metrics_lifecycle_and_auxiliary_disposal -- --exact --test-threads=1
```
