# Touch double taps differ on Android and iOS web

* `widgets/selectable_region_test.dart:1545`: an Android web double tap
  selects the initial word. Subsequent movement leaves that word intact.
* `widgets/selectable_region_test.dart:1593,1645`: on iOS web the second
  tap alone leaves the initial caret at 2. Its first drag movement
  initializes word selection, then extends or retracts by whole word
  and space boundaries. Releasing the second tap without moving leaves
  the caret unchanged.

The three pinned Chromium registrations and the mounted Incular WASM
comparisons passed, including Fuchsia's Android-like browser drag rule.
The browser context-menu and outside-tap proofs still run in the same
focused probe.
