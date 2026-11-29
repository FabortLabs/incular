# TreeSliver paint windows and row extents

Pinned Flutter: `ab2912035e160d9cad6306df307576da6128ebdb`.

All five original registrations in `rendering/sliver_tree_test.dart` ran successfully on the reference. The paired case in this change is :614, "only paints visible rows". The native test uses the same expansion state and order, 200-pixel rows, an 800×600 viewport, and scroll positions 0 and 200. The scrollable range ends at 800. A real painter records only First, Second and Third at zero. Gamma is already materialized but has not painted. It is painted on entry at offset 200, without remounting or repainting the unchanged pictures above it. A fixed-extent control also proves the viewport does not rely on an incidental clip to suppress cached drawing.

The old implementation painted all seven rows. Cache-only rows now keep their layout and semantic reach without running paint, entering the picture tree or taking hit tests. They become eligible as their interval crosses the paint window.

Two authored Flutter fixtures compare exact row positions with a 20-pixel uniform height and independently supplied heights of 30 and 10. Before the fix the native first row remained 40 pixels high even with a smaller declared extent. Fixed extents now seed the position index with their real value. The estimate no longer overrides smaller callback-supplied values. These authored fixtures do not count as original registrations.

The file's basic layout is only partially compared by these geometry controls: the exact stock row text, toggle icon, and all three built-in indentation sequences were not mirrored. Both animation registrations also remain open.

Thirty focused native tests passed across tree rendering, other advanced slivers, accessibility cache, sliver opacity, and render reattachment.

## Axis diagnostics

The original at :65 rejects up, left, and right with an AxisDirection.down diagnostic. Native mounted viewports with those three directions had all laid out without a diagnostic. The check now uses the actual direction from the sliver's layout constraints, after ambient direction and reversal have resolved. The panic is debug-only, as in Flutter. All six focused native tree-sliver checks passed, including the three rejected directions and the downward controls.
