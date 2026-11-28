# Paragraph device pixel ratio

Reference: Flutter `ab2912035e160d9cad6306df307576da6128ebdb`, `rendering/paragraph_test.dart:421`, `:447`, and `:456`. All three originals passed in the native runner and in Chromium.

The retained Incular paragraph defaults to 1, accepts 2 at construction before any layout, and exposes 2.5 in its retained render diagnostics. A pure 1→2 change never invalidates layout: the shaped glyph cluster storage and logical size are unchanged. Native paint remains clean; the browser marks the paragraph for paint once, and writing the same 2 again is a no-op. The public Rust `RichParagraph` builder can also override the inherited ratio, which otherwise falls back from MediaQuery to the view. The wgpu surface still owns raster scale.

Focused native checks passed: 2 device-ratio and 2 existing rich text paint tests. The mounted browser probe also rechecked native DOM selection, mobile fallback, and Fuchsia handle dragging. No full workspace tests were run.
