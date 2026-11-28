# Fuchsia web handle drags leave the canvas toolbar closed

Reference: Flutter `ab2912035e160d9cad6306df307576da6128ebdb`, `widgets/selectable_region_test.dart:775`. The original Fuchsia test passed in Chromium.

The Incular WASM probe mounts the region with real browser-selection support and caller-provided handles and toolbar. Touch long-press selects “world” (6–11), mounts both handles, and leaves the widget toolbar unmounted. Dragging the start, then the end, produces 1–11 and 1–20 respectively. The toolbar stays unmounted during each drag and after release. The existing desktop DOM and Android/iOS fallback checks ran in the same Chromium probe.

No production changes were needed; this adds behavior coverage for the existing browser-owner gate. No full workspace tests were run.
