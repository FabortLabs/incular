# Portal MediaQuery insets come from the target overlay

Flutter originals `widgets/overlay_portal_test.dart:157,218` passed.
An overlay child receives padding, viewPadding, and viewInsets
from the overlay where it is placed. A root-targeted portal uses
the outermost overlay. It does not take the host's MediaQuery
size, text scale, direction, or other declaration-site inheritance.

Incular's contextual OverlayHost supplies these three values to
a mounted portal only while its overlay child is visible. When
no such host is declared, the existing view-level portal and
its original inherited context are unchanged. The focused native
scenes verify outer versus inner padding, all four expected
dimensions and insets, and a live bottom-inset update. The
right-to-left declaration and its smaller viewport are retained
in the root overlay. All 41 focused native portal controller,
layout and lifecycle tests passed.

This is the overlay-context and inset behavior. It is not an
implementation of Flutter's full OverlayEntry manager.
