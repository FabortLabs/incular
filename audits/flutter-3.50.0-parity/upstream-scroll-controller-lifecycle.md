# Scroll controller lifetime at viewport teardown

The pinned `widgets/scroll_controller_test.dart:176` registration
passes. A mounted list starts a one-second linear driven scroll; the
same later frame that reaches the target replaces its viewport. An
authored Flutter control confirms the transient tick reports offset
1000 while attached, then the scroll future completes once, the client
detaches, and no later tick escapes.

The native mounted test verifies the same last update and order, and
checks that the retired driver completes and cannot publish into the
next frame. It does not reinterpret a valid transient tick preceding
disposal as a stale callback.

The pinned no-position read/write and multi-position write tests also
ran, but are not paired here. Incular's current controller stores one
position and its viewport lease, while Flutter also exposes a controller
that can fan writes out to multiple positions. Keep the existing lease
safety separate from a future multi-position controller surface.
