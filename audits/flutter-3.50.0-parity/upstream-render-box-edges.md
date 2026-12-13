# Render box constraints, offstage layout and retained reparenting

Pinned Flutter 3.50.0 `ab2912035e`. Four exact originals passed.

- `rendering/constraints_test.dart:13`: an 800×600 viewport contains a
  tight 200×200 FractionallySizedBox. Width factor 2 and height factor 0.5
  lay its child out at 400×100 without growing the box. All three sizes
  match through retained layout.
- `rendering/constraints_test.dart:34` pairs the raw-bound validation;
  see [the exact NaN diagnostics](#raw-constraint-validation-reports-every-nan-bound).
- `rendering/offstage_test.dart:13`: the 10×10 preferred child lays out at
  800×10 under the enclosing tight width, but its painter never runs.
  Showing the same retained child then calls the painter once, without
  changing its geometry. `WidgetTree::element_layout_size` distinguishes
  a mounted element with no successful layout from one measured at 0×0.
  The new native fixture checks both without changing world-space probes.
- `rendering/relayout_boundary_test.dart:9`: removing intermediate
  100×100 wrappers changes the global key's parent without replacing
  the element or render object. The custom layout counter stays at one,
  matching Flutter. A resize to 75×75 does trigger layout on that same
  render object.

Native targets: `flutter350_render_box_edges` and
`flutter350_constraints_normalization`. These are layout, validation,
and painter callback tests, not pixel comparisons.

The wider sizing check also turned up a stale ConstraintsTransformBox
test: it expected a clip for a child smaller than its parent. The updated
test covers fitting with clipping enabled, and overflow with clipping
both disabled and enabled. It preserves the prior Flutter-backed
[overflow-only clip rule](upstream-constraints-transform.md).


## Opacity child semantics

Both pinned originals from `rendering/semantics_and_children_test.dart`
passed. At :22, mounted opacity exposes exactly the one child at 1,
0.5, 0.25 and 0.125, then removes, restores, and removes it as alpha
crosses zero. The native control also verifies the effective 8-bit
threshold at 0.001 and 0.003. At :41, a real animation controller starts
at zero, changes before mounting, and contributes its current value
on first layout. Repeated crossings update the same mounted subtree
without replacing its widget. A separate pinned raw render probe
detaches the same opacity object: the detached object still visits
its child using the last alpha until reattachment refreshes that
value. Incular's actual unmount retires the render instead. The
native test verifies the old child is gone, a controller mutation
does not expose a detached child, and remount creates a new render
that reads the current value before any further assignment. This is
a paired attachment-model difference, not a change to the matching
mounted selection of semantic children. Both original Flutter tests,
the authored detach probe and eight focused native checks passed.

All 13 targeted box edge, opacity, and proxy widget tests passed.

## Independent layout and paint

Both exact pinned `rendering/independent_layout_test.dart` cases
(:41 and :75) passed. The native `flutter350_independent_layout`
target mounts an ordinary Runtime beside an independently driven
retained tree. In both drive orders the other tree remains unmeasured
and unpainted. Layout measures the constrained child at 800×10;
updating the isolated compositor does not invoke the painter, and
the explicit paint phase does. This verifies pipeline isolation, not
a native window or framebuffer.


## Raw constraint validation reports every NaN bound

The exact pinned `rendering/constraints_test.dart:34` passed. Incular
keeps the validated `Constraints` type separate from raw
`ViewConstraints`. Like the Flutter fixture, the native test constructs
each raw value first, then validates it. All three complete diagnostic
strings match, including the ordered field names, punctuation, Infinity
spelling and NOT NORMALIZED suffix. The fallible layout constructor
continues to reject invalid bounds; the panicking constructor now also
prints the cause.

Authored controls distinguish NaN precedence, negative minima, inverted
ranges, and tight infinity that is valid raw input but cannot be applied
to a box. Unbounded maximums are still allowed. The three focused Rust
targets `constraints`, `flutter350_constraints_diagnostics`, and
`flutter350_constraints_normalization` passed 15 checks in total.
