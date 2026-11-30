# Two-dimensional viewport guard behavior and cell ordering

All five unchanged pinned originals in `widgets/two_dimensional_viewport_test.dart`
passed. Native evidence is in `flutter350_two_dimensional_viewport_guards`.

| Line | Native result |
| --- | --- |
| 1482 | The mounted scroll view accepts tight zero-width and zero-height constraints, lays out at exactly zero size, and completes compositing and paint. |
| 1503 | Swapping either direction onto the wrong axis, or swapping both, rejects the configuration. Native checked APIs return nonmutating typed errors; a mounted viewport still places its diagonal corners at the original offsets. |
| 1600 | The new numeric comparison returns the exact signed difference, prioritizing columns, and retains the ordinary Rust lexicographic ordering. Display uses the same field spelling and punctuation. The native test also checks the reversed comparison and the largest possible unsigned index. |
| 1625 | Partial. The descriptor shared by the live tree validates both axis directions, and an invalid pair cannot be installed. Incular has no independent, public low-level render viewport subclass constructor equivalent to the one Flutter tests. |
| 2841 | A 51 × 51 grid whose builder only produces cells past column 10 lays out, composites, and paints an 800 × 600 viewport without materializing any child. The builder is exercised, not skipped. |

Native command: `cargo test --locked --offline -j1 -p incular-widgets
--test flutter350_two_dimensional_viewport_guards -- --test-threads=1`.
