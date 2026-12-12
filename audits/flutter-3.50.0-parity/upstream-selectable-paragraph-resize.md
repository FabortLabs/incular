# Paragraph selection after a window resize

Reference: Flutter `ab2912035e160d9cad6306df307576da6128ebdb`, `widgets/selectable_region_test.dart:1675` and `:1733`. The original cached-rectangle probe passed on all six platforms and the cached word-hit-box probe passed.

The mounted tests drag across the original centered sentence, resize the viewport from 800 × 600 to 800 × 400, check that the paragraph moves by exactly 100 logical pixels, click to collapse to offset 0, and repeat the original drag. The companion fixture clears the previous range after the resize and double-clicks the same glyph to select “Good” at 25–29 again. The latter passed unchanged. The former found that Incular retained a collapsed range internally but omitted it from its paragraph selection list. The list now reports the zero-width range on its owning paragraph without painting a highlight or duplicating keyboard-generated ranges.

The focused native suites passed: 12 mounted cases and 42 inline-selection cases. No full workspace tests were run.
