# A trackpad pan with or without a live scroll range

Flutter 3.50.0 `packages/flutter/test/widgets/scrollbar_test.dart:3175`
passed on the pinned Linux test runner. The mounted Incular regression
sends absolute trackpad Start/Update/End packets in both directions.
With 100 px content in a 600 px viewport, offset stays at zero without
thumb ink or a crash. After replacing content with 700 px, the same
gestures take the position from 0 to 100 and back to 0.

The absolute pan protocol previously reached application gestures, but
ordinary scrolling viewports never entered that gesture arena. They now
use their own axis, configured drag devices, viewport transform, drag
start behavior, physics, and velocity settings. An accepted viewport
participant owns a real drag activity and cannot mutate or finish a
replacement attachment. This route is separate from OS aggregate gestures,
discrete mouse wheel signals, and synthetic touch contacts. There is no
claim here about nested cross-axis ordering or platform host event adapters.

## Desktop directions and nested axes

All four desktop policy variants in the pinned cases at :3225 and :3318
passed. The native fixture in `flutter350_trackpad_scroll_viewports.rs`
sends 50 motion intervals at 500 logical px/s and advances frames until
scrolling actually settles, including ballistic and spring motion.
For both axes, negative pan moves toward increasing offsets and positive
pan returns to the start. A smaller fling travels past its 100 px drag.
Native bouncing previously left a residual offset of about 0.000001 px
after the final spring frame; the last owned step now targets the
simulation's exact position instead of adding another rounded increment.
Both offset extrema are checked exactly.

For the nested case, a vertical ListView with its default scrollbar
contains a horizontal ListView. From the same hit point, vertical pans
traverse the outer 400 px range without moving the inner view, and
horizontal pans traverse the inner 200 px range without moving the outer.
Both directions and all four configured desktop policies are covered.
These are framework-level tests, not physical-host trackpad tests.
