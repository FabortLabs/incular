# Scroll view hit behavior

Pinned Flutter `ab2912035e160d9cad6306df307576da6128ebdb`:

- `widgets/scrollable_test.dart:82`: all six scroll-view constructors pass the explicit hit policy through to the mounted gesture surface. The native counterpart inspects the retained element for SingleChildScrollView, CustomScrollView, ListView, GridView.extent, PageView, and ListWheelScrollView. It then sends an actual pointer tap with both translucent and opaque configurations.
- `widgets/scrollable_test.dart:143`: tapping the blank center of a translucent SingleChildScrollView triggers the opaque detector behind it. The native default-opaque control does not trigger that detector.

Blank translucent scroll views previously returned themselves as the retained hit target, blocking the underlying tap. ListWheelScrollView also lacked the configured hit policy. A translucent scroll surface now joins drag recognition without claiming a blank point. Opaque surfaces and hits on actual children still stop sibling traversal.

An authored Linux Flutter probe and its native runtime counterpart distinguish wheel signals from touch drags over a blank translucent surface: a 72-pixel wheel sample leaves the offset at zero; two 80-pixel touch moves advance the position by exactly 80 pixels, since the first move starts the drag. The underlying tap is canceled. In Flutter the pointer-signal listener defers to the gesture detector's hit result, whereas the translucent detector itself is still on the touch hit path. This control is not counted as an upstream scenario.

Focused native run: four hit behavior, eleven scroll keyboard dismissal, and seven scroll position tests.
