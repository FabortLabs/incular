# Logical and physical view bounds

Two originals from Flutter `ab2912035e160d9cad6306df307576da6128ebdb` ran and passed:

- `rendering/view_test.dart:71`: compares view configurations and their hashes, varying the logical bounds, physical bounds, and device pixel ratio. The native `flutter350_view_configuration` fixture verifies these fields participate in equality and that equal configurations hash equally. It also checks the default, scale matrix, and whether a new ratio requires a matrix update.
- `rendering/view_constraints_test.dart:11`: a view using ratio `1.912500023841858` must present exactly `1008 × 2198` physical pixels. The native `flutter350_view_constraint_layout` fixture mounts and measures the actual retained root under the derived logical bounds, then verifies that converting the measured size yields the same physical dimensions. This covers the host size contract, not a window screenshot.

Incular keeps logical layout in f32, so it divides at host precision before narrowing. Conversion back to physical size scales before clamping to the host bounds. The raw host surface allocation is unchanged. The adjacent box-constraint arithmetic fixture also passed.

## Root paint bounds and debug overlay

Pinned `rendering/view_test.dart:28,82` passed. The runtime's root
paint bounds use the measured logical layout and device pixel ratio;
the native test exercises three real metrics changes, including 2.5×,
without feeding physical sizes back into widget layout.

Debug view callbacks draw on top of retained content, can remove a
later callback before its turn, and do not request a frame when added
or removed. The native test compares actual rectangle order before,
during and after registration, including previously retained buffers.
Incular keeps registrations view-local and returns a disposable
subscription rather than altering Flutter's static registry; release
builds do not install them. All four focused native tests passed.

## Resizing and pre-layout configuration

Pinned `rendering/view_test.dart:41,57,104,121` passed. The native
runtime preserves its actual compositor root layer through identical
metrics and the original 100×100 to 100×1117 logical resize at 2×.
Two configurations supplied before the first layout use the latest
200×300 logical size at 2× and never prepare from the old metrics.
Those :57 and :104 contracts pair.

### Ratio-only layer ownership and cold constraints

The pinned :41 and :121 originals and the authored
`render_view_ratio_transition_test.dart` passed. With logical bounds
held at 20 × 20, setting equivalent metrics preserves Flutter's root
layer; moving from 2× to 5× replaces its scale layer and changes
physical paint bounds from 40 × 40 to 100 × 100 before the next
layout flush. The same render child still hits at logical (19, 19).

The mounted native runtime also ignores equivalent metrics, updates
physical paint bounds immediately on a ratio change, and schedules
presentation. Its retained root layer and child render IDs stay
unchanged with zero render layouts and zero render repaints. The
recorded display list is identical, and converting physical (95, 95)
with the new metrics still hits the original child. This differs from
Flutter's layer lifecycle, not its tested geometry; no physical-window
pixel or backend repaint count is implied.

A real native LayoutBuilder receives the original 1–2 and 3–4
logical intervals when the frame is configured at 3×. Its out-of-range
10 × 1 child becomes 2 × 3 with a 6 × 9 physical frame. The cold
runtime supplies default metrics and zero placeholder paint bounds
without invoking the builder, rather than exposing Flutter's
unconfigured `RenderView.constraints` getter and exception. A later
tight 5 × 6 frame reuses the mounted root. Both original cases are
paired differences. All eight focused native checks passed.
