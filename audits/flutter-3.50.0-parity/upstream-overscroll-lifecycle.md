# Overscroll indicator layout and lifecycle

Four exact pinned registrations at `widgets/overscroll_indicator_test.dart`
:735, :747, :783 and :802 pass. `flutter350_overscroll_lifecycle` compares
the same null/empty and tight-zero cases and drives a real input-generated
stretch spring, removing the indicator while the effect is still active.

The native scroll view originally lost its element on the first stretch
because the implementation replaced an unwrapped child with a new
transformed subtree. It now keeps one transform at rest, at both stretch
edges, and when returning to rest. The per-axis pivot and medium filtering
when stretched match Flutter's non-Impeller transform fallback. The
existing wgpu renderer still handles the transform. The additional pinned
`stretch_effect_retention_test.dart` verifies child identity across
0 → .5 → .25 → -.5 → 0, and the native test checks both identity and extent.

On disposal the old viewport is removed during reconciliation, with no
stale callback after dozens of compositor frames. The focused native
glow, stretch, and platform overscroll renderer tests remain green. This
lifecycle case does not certify the entire fling trajectory.

## Repeated pull glow timing

The pinned :22 registration passes. The added pinned
`overscroll_glow_timing_test.dart` and the native counterpart both
observe ten accepted -5-pixel pulls in a 600-pixel viewport, and alpha
bytes `[0, 0, 1, 3, 4, 6, 8, 10, 11, 13]` across their 20 ms frames.
A zero-time drag and stationary touch remain invisible; the white glow
is alpha 13 on release and recedes to nothing.

The earlier native output was `[0, 0, 1, 2, 3, 5, 6, 8, 10, 11]`. Flutter
updates the beginning of its opacity and size tweens before evaluating
the end using the same in-flight controller. Reusing the first sample
for both endpoints understated the glow. The native fix preserves the
evaluation order without changing scheduler time.

## Edge routing, pointer position, and paint offsets

The five pinned registrations at :85, :133, :265, :646 and :688 pass.
The native `flutter350_overscroll_edge_routing` target reads the
transformed, clipped circle paint after real gestures.

- Moving left and right changes the circle center, including during one
  diagonal drag. The displacement clock now samples elapsed zero on its
  first tick, before the first real movement interval.
- A horizontal glow ignores vertical notifications. The initial layout
  publishes the actual viewport size before the first drag; it no
  longer relies on a compositor tick to do so.
- Listeners set the leading or trailing glow 50 pixels inward, and the
  same glow follows 30 pixels of reverse scrolling back toward its edge.
  A veto is independent of stopping notification propagation.
- The pinned implementation calls confirmation at every delivered
  overscroll, including all ten events of a slow drag. The extra
  `overscroll_edge_confirmation_test.dart` observes this cadence,
  verifies veto, and shows that the animation replaces rather than
  multiplies the configured glow color's alpha.

No claim is made here about the depth of the confirmation object after
crossing another viewport.

## Reversed, horizontal, and nested viewports

The five pinned registrations at :56, :174, :202, :232 and :292 pass.
Down and up scroll configurations keep a downward finger pull on the
same physical top edge while changing which logical edge is leading.
A second, opposite pull can display both independent glows in vertical
or horizontal scrolling, and both disappear after settling. The native
tests inspect the positions and rotation of these actual draw commands.

The depth-one explicit vertical predicate outside a horizontal viewport
observes the inner vertical overscroll and adds its glow alongside the
inner default Android glow. No production changes were needed for these
five comparisons.

## Centered slivers, settings and edge clamp

The remaining five registrations at :334, :354, :421, :465 and :522
pass in both implementations.

- A 2,000-pixel pull in a vertical list nested in a PageView settles
  without throwing or replacing the list.
- Updating reverse direction and glow color on the same mounted
  horizontal view preserves its identity and produces the expected
  green and blue paints, each at alpha 10.
- A keyed center keeps the preceding sliver out of view until dragging
  reveals it. At that sliver's scroll edge the glow remains at the
  viewport edge without an override, and 50 pixels inside with one.
- Both edges move inward by 50, then 20 pixels during reverse scroll.
  At and beyond the 50-pixel return distance, the paint stays on the
  viewport edge instead of crossing it.

No additional production changes were needed for these registrations.
All 20 cases in `widgets/overscroll_indicator_test.dart` are now paired.
