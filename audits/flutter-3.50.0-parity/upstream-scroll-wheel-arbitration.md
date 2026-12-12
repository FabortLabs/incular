# Scrollable wheel arbitration

Three exact scenarios in the Flutter revision
`ab2912035e160d9cad6306df307576da6128ebdb` pass against the native
`flutter350_scroll_wheel_arbitration` suite.

- `widgets/scrollable_test.dart:448`: competing vertical viewports
  choose the innermost position. Its +20/-30 samples end at zero, as
  does the unaffected outer position.
- `widgets/scrollable_test.dart:1088`: a wheel over the outer content
  moves the outer position 0→20; a subsequent wheel over the inner
  NeverScrollable list moves the outer 20→0, leaving the inner at zero.
- `widgets/scrollable_test.dart:1723`: at the outer vertical start a
  diagonal (20, -20) moves only the inner horizontal view by 20. The
  platform receives one `allowPlatformDefault = false` response.

The authored `nested_wheel_claim_test.dart` control shows that a
30-pixel signal ten pixels before the inner boundary does not donate
the other twenty to the parent. A new signal at the boundary moves
the parent by thirty. A diagonal input does not donate its unused
axis either; if nobody moves, the platform is allowed to act.

The old physical-signal path let its distance coordinator apply one
event to multiple viewports. Metadata-bearing discrete signals now
resolve one claimant based on hit order, offset and physics. The
separately documented low-level Incular scroll-distance entry point
still coordinates remainder for callers using that command. This
comparison does not cover keyboard modifier configuration or the
position-only compatibility path of desktop input.
