# Rendering: layout validation and diagnostic sizing

All four selected pinned reference registrations passed unchanged.
Two native layout-edge tests and ten TableBorder tests passed.

| Original | Native comparison |
| --- | --- |
| `non_normalized_constraints_test.dart:38` | Partial. Real retained constraints mapping rejects `minWidth=100, maxWidth=50` before the child gets a layout callback. The structured error identifies the transform and reports non-normalized output. Rust does not append the original Dart RenderFoo stack frame and source location. |
| `performance_overlay_test.dart:9` | Paired for layout. The four pinned option bits now select zero, one, or two rows on the same retained overlay. Display and visualize for one category share its 80 px row, and min and max intrinsic height agree with the mounted height. Unknown bits add no rows. The legacy dormant placeholder still paints nothing. |
| `table_border_test.dart:114` | Paired. `TableBorder::lerp_ref` returns the exact borrowed shared endpoint, and two absent endpoints stay absent. A pinned authored control also shows that distinct equal input objects interpolate to square corners while returning the original retains its radius. The native control draws both results: only the shared input emits the rounded ring, and absent strokes create no paint. The exact original, authored probe and eleven focused native cases passed. |
| `dynamic_intrinsics_test.dart:112` | Reference only. Flutter injects an overridable render class returning negative intrinsic extents and its debug protocol reports the violations. Native retained render kinds do not expose a user-overridable RenderBox callback here, so constructor or input validation is not the same case. |

The exact table-border and performance-overlay registrations add paired
credit here.

## Mounted masked performance diagnostics

`PerformanceOverlay::with_options_mask` observes the owning application's
hub only while at least one supported bit is enabled. Separate mounted
checks verify retained frame CPU and available wgpu GPU main-pass
samples, selection of measurement labels versus graph drawing, budget
coloring and detachment of the observer when disabled. A standalone
tree reserves the selected geometry without fabricating measurements.
The legacy all-enabled panel remains unchanged.

This compares Flutter's intrinsic sizing contract, not its rasterizer
layer output. The native graph shows up to 60 actual published samples
per category; unavailable GPU timing is not treated as CPU time or
presented as an exact match for Flutter's engine graph.
The exact pinned sizing case, 15 focused native checks, and the
default-feature-free facade build passed.

```sh
r=audits/flutter-3.50.0-parity/run-reference-linux.sh
bash "$r" upstream rendering/non_normalized_constraints_test.dart 'Stack parsing in non-normalized constraints error'
bash "$r" upstream rendering/performance_overlay_test.dart 'RenderPerformanceOverlay intrinsic height respects optionsMask'
bash "$r" upstream rendering/table_border_test.dart 'TableBorder.lerp identical a,b'
bash "$r" upstream rendering/dynamic_intrinsics_test.dart 'Intrinsic checks are turned on'
cargo test --locked --offline -j1 -p incular-widgets \
  --test flutter350_render_layout_edge_cases --test flutter350_table_border -- --test-threads=1
```
