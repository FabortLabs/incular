# Mounted accessibility inspector

Both unchanged registrations in Flutter 3.50.0
(`ab2912035e160d9cad6306df307576da6128ebdb`)
`widgets/accessibility_inspector_test.dart` passed on the pinned Linux runner.

- **:18, matched observations.** A disabled query reports the same
  disabled error. Enabling semantics returns a mutable empty reply. Reading
  before the first semantics frame reports the same pending-root error and
  schedules a frame. The mounted tree contains the button flag, tooltip,
  increment/decrement actions and values, and all three semantic children in
  both child-order arrays. The scaled 48 × 48 native control reports a
  local rectangle and exact parent-relative 4 × 4 scale, while the graph
  itself still keeps the projected 96 × 96 logical window bounds. Disposing
  the inspector's lease does not release independently enabled accessibility.
- **:161, matched findings.** Both queries return the same mounted nodes.
  The unlabeled 20 × 20 tappable node has all three issue rules under its
  actual ID, with the expected description fragments. The labeled 48 × 48
  button has no issues. A pinned authored control verifies that the passive
  image flag alone does not make the image an unlabeled-leaf violation;
  the image remains visible in the returned graph.
- The native inspector selects an explicit runtime, uses its retained
  published graph, and has no Dart VM extension registration. An authored
  native control verifies the 44 px iOS and 48 px Android thresholds at 45 px.

## Parent-relative local geometry

An authored pinned Flutter fixture nests a half-scale child at (11, 13)
inside a twice-scaled semantic parent. Incular's inspector reports the same
local 40 × 30 child rectangle and all 16 entries of the parent-relative
matrix. It does not multiply the parent scale into the child's matrix.
The committed probe can be run with the pinned reference runner:

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh probe accessibility_inspector_relative_geometry_test.dart
```

Before this follow-up, the pair exposed only projected window bounds.
Unrepresentable or non-affine bases retain that fallback explicitly marked
as `rectSpace: "window"`; the inspector does not fabricate a flat matrix
for a depth-transformed node. This remains a native diagnostic fallback,
not full Flutter 3D or Dart VM transport parity.

Nineteen focused native tests passed across the inspector, evaluation
service, accessibility forest and sliver semantics restart. Authored
controls add no upstream registration credit.
