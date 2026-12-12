# Design-neutral Expansible

All 13 originals in the pinned Flutter 3.50.0
`packages/flutter/test/widgets/expansible_test.dart` passed. The
registration whose name says “ExpansionTile” also mounts the neutral
Expansible, not Material. No design-system widget was changed.

The [native mounted tests](../../crates/incular-runtime/tests/flutter350_expansible.rs)
check behavior rather than API names:

- Controllers expand, collapse, and toggle from real header taps and
  direct calls. Listeners see each actual change once and stop after
  their subscription ends. A pre-expanded controller shows its body
  on the first frame. A replacement controller takes over without
  remounting the header or listening to the old controller.
- Header and body builders receive the live raw animation; a custom
  composition can keep the header and omit the body. The built-in
  header never imposes a tap action, border, or design-system style.
- With the default maintain-state setting, the body is offstage and its
  tickers are disabled when fully closed, without losing its element.
  Disabling state retention removes it only after the closing
  animation finishes. The [pinned neutral probes](reference-probes/test/neutral_expansible_state_test.dart)
  independently verify that lifecycle and first-frame PageStorage
  restoration after a real remount.
- The 14 px header and 50 px body reach the same clipped geometry as
  Flutter: bottom y=56.08984375 at 60 ms into the ease-out opening,
  y=64 after completion, and y=46.91015625 halfway through the ease-in
  closing. Explicit AnimationStyle wins over the fallback clock and
  curves. No-animation opens and closes in one frame. Zero-size
  constraints remain zero through both transitions.

Ten focused native tests, 13 pinned originals, and two authored pinned
tests passed.
