# Rendering: layout validation and diagnostic sizing

All four selected pinned reference registrations passed unchanged.
Two native layout-edge tests and ten TableBorder tests passed.

| Original | Native comparison |
| --- | --- |
| `non_normalized_constraints_test.dart:38` | Partial. Real retained constraints mapping rejects `minWidth=100, maxWidth=50` before the child gets a layout callback. The structured error identifies the transform and reports non-normalized output. Rust does not append the original Dart RenderFoo stack frame and source location. |
| `performance_overlay_test.dart:9` | Partial. A dormant mounted overlay has min and max intrinsic height zero at width 100, lays out at zero, and paints no visible rectangle. The active native tools overlay and runtime diagnostics have different sizing; Incular does not expose Flutter's independent stats mask with one intrinsic 80 px row per enabled category. |
| `table_border_test.dart:114` | Paired. `TableBorder::lerp_ref` returns the exact borrowed shared endpoint, and two absent endpoints stay absent. A pinned authored control also shows that distinct equal input objects interpolate to square corners while returning the original retains its radius. The native control draws both results: only the shared input emits the rounded ring, and absent strokes create no paint. The exact original, authored probe and eleven focused native cases passed. |
| `dynamic_intrinsics_test.dart:112` | Reference only. Flutter injects an overridable render class returning negative intrinsic extents and its debug protocol reports the violations. Native retained render kinds do not expose a user-overridable RenderBox callback here, so constructor or input validation is not the same case. |

Only the exact table-border registration adds paired credit here.

```sh
r=audits/flutter-3.50.0-parity/run-reference-linux.sh
bash "$r" upstream rendering/non_normalized_constraints_test.dart 'Stack parsing in non-normalized constraints error'
bash "$r" upstream rendering/performance_overlay_test.dart 'RenderPerformanceOverlay intrinsic height respects optionsMask'
bash "$r" upstream rendering/table_border_test.dart 'TableBorder.lerp identical a,b'
bash "$r" upstream rendering/dynamic_intrinsics_test.dart 'Intrinsic checks are turned on'
cargo test --locked --offline -j1 -p incular-widgets \
  --test flutter350_render_layout_edge_cases --test flutter350_table_border -- --test-threads=1
```
