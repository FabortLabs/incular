# Secondary click on an application-defined selectable

The authored `custom_selectable_surface_test.dart` probe mounts a neutral
Flutter SelectableRegion with a custom render selectable. It compares the
selection events caused by mouse input, not toolbar styling. At (432, 288),
secondary click gives the region primary keyboard focus. Linux, Windows,
Android and Fuchsia dispatch a character edge for each endpoint without an
intermediate Clear. On iOS and macOS it dispatches SelectWord instead.

After touch selects a word, the non-Apple policies preserve it at (355, 281).
The selection rectangle is local to the centered target. The right edge at
x = 380 is excluded from containment and collapses the selection rather than
preserving it. Apple still dispatches SelectWord on both hits.

Incular's mounted custom surface initially did not receive a secondary
tap-down and failed to gain focus. The focused regression sends the real
secondary button with metadata and verifies the platform policy, event
coordinates and selected text. Existing primary tap, drag, handle and
editor-menu tests cover the neighboring input paths. All 30 expanded
Flutter probes and 36 focused Rust tests passed.

This selection-event comparison first covers a translated surface.
The rotated case is checked separately below.
It does not add an original Flutter registration to the coverage ledger.

## Optional custom menu

The neutral reference also mounts an explicit context menu on a real
custom selection. On Linux a second secondary click dismisses a visible
menu at a different point without dispatching any selection event.
On macOS the matching click position dismisses it. In both cases the
selection and keyboard focus remain, while the touch handles disappear.
A subsequent click restores the handles and opens the menu
with its primary anchor at the new pointer location and no secondary
anchor. A primary click closes it without dropping keyboard focus.

The native builder shares the existing text-context-menu ownership and is
positioned in the overlay, not at a second offset from the selectable. The
initial mounted regression exposed an erroneous extra (320, 350) offset
when the regular anchored portal placed already view-relative content
below its target. The view-menu path uses the overlay's bounds, as the
editor toolbar does, while leaving generic anchored context menus alone.
No default menu, artwork, or actions are supplied.

All 32 expanded authored Flutter probes and 43 focused Rust tests passed.
Four required headless Vulkan tests also passed. The menu capture checks
every pixel in its 800×600 frame: the only nontransparent pixels belong
to the supplied rectangle at the right-click anchor plus the requested
offset, and toggling the menu restores the exact empty frame. The
neighboring handle/magnifier and border-free editor focus captures pass
unchanged. The optional builder only opens on secondary click; automatic
touch toolbars and operating-system menus are outside this comparison.

## Rotated selection bounds

The pinned target rotates 45° around its center. At (411, 270), the
pointer is outside the original local selection rectangle but inside its
transformed screen-space bounding rectangle. Flutter preserves the range
without sending either edge event. At (430, 270), both endpoints instead
move to that position. This holds with `transformHitTests` true or false.

The previous native test at (411, 270) collapsed the range into a new
caret. The custom detector now checks the mounted paint transform, rather
than using a pointer's hit-test transform as a proxy for paint. The
translated and half-open edge controls remain unchanged. The reference
exercises two rotated policy variants; all 34 authored Flutter probes
and all 77 focused Rust checks passed. The adjacent long lazy selection
case retained 18, 64, 18 and 18 mounted rows through extension,
contraction and clear. No device timing conclusion is drawn from it.
This result does not compare a changing transform during tap arbitration
or add an original Flutter registration.
Four required headless Vulkan checks also passed after the gesture change:
custom menu paint and cleanup, exact handle and magnifier coverage, and
empty-editor click focus without an extra border.

## A transform change while secondary tap-down waits

A competing parent recognizer keeps the click at (411, 270) from being
delivered at press time. The target rotates under the held pointer
before delivery. Flutter uses the new paint bounds, re-shows the
handles, and preserves the range in both cases: the pointer is held
past the tap-down deadline or it is released before the deadline.

The previous native recognizer used the paint transform captured at
press time and collapsed the range. Its pending custom secondary
handler now refreshes from the mounted paint geometry before timer or
pointer delivery without restarting the arena. The original hardware
position is retained. The focused test verifies one changing/finalized
pair and no collapsed edge after either route. Ordinary taps skip the
extra refresh work. All 36 authored Flutter cases and 78 targeted
Rust checks passed; no upstream registration is added.
Four required headless Vulkan captures passed again, including unchanged
handle, magnifier, secondary-menu, and empty-editor focus pixels.
