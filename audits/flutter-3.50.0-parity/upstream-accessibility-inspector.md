# Mounted accessibility inspector

Both unchanged registrations in Flutter 3.50.0
(`ab2912035e160d9cad6306df307576da6128ebdb`)
`widgets/accessibility_inspector_test.dart` passed on the pinned Linux runner.

- **:18, paired with a difference.** A disabled query reports the same
  disabled error. Enabling semantics returns a mutable empty reply. Reading
  before the first semantics frame reports the same pending-root error and
  schedules a frame. The mounted tree contains the button flag, tooltip,
  increment/decrement actions and values, and all three semantic children in
  both child-order arrays. The scaled 48 × 48 native control projects to a
  96 × 96 rectangle. Flutter instead exposes a parent-relative 4 × 4
  matrix and local rectangle; Incular exposes logical window bounds and
  does not claim that matrix. Disposing the inspector's lease does not
  release independently enabled accessibility.
- **:161, matched findings.** Both queries return the same mounted nodes.
  The unlabeled 20 × 20 tappable node has all three issue rules under its
  actual ID, with the expected description fragments. The labeled 48 × 48
  button has no issues. A pinned authored control verifies that the passive
  image flag alone does not make the image an unlabeled-leaf violation;
  the image remains visible in the returned graph.
- The native inspector selects an explicit runtime, uses its retained
  published graph, and has no Dart VM extension registration. An authored
  native control verifies the 44 px iOS and 48 px Android thresholds at 45 px.

Ten focused native tests passed across the inspector, evaluation service,
and accessibility forest. The two authored controls add no registration credit.
