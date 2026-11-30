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
