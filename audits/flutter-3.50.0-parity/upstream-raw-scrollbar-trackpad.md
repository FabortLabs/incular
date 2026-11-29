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
