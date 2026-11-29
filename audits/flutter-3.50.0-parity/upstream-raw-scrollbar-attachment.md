# Always-visible scrollbar requires a position

The two original registrations named
`RawScrollbar.thumbVisibility asserts that a ScrollPosition is attached`
at Flutter 3.50.0 `packages/flutter/test/widgets/scrollbar_test.dart:1287,1324`
passed on the pinned Linux runner.

The runtime fixture mounts the scrollbar with a fresh controller, then
independently attaches the child viewport to another controller. It verifies
a typed debug-frame configuration error identifying the missing position
and confirms the viewport retained its own attachment. Checking at the end
of layout allows lazy descendants and siblings to attach before validation.
An attached position with zero scroll range remains valid, and turning off
always-visible mode permits a detached position. The latter cannot satisfy
a subsequent always-visible check merely because it retained obsolete
viewport metrics.

Incular also supports external hosts that explicitly publish scroll geometry
without a widget lease. Those metrics still support mounted and standalone
scrollbar use. This does not implement Flutter's separate implicit
primary-controller selection or the later assertion when a previously
hidden scrollbar becomes interactive.

Line 2564 also passes. A scoped media change rebuilds the LayoutBuilder and
removes the always-visible scrollbar during layout. The frame no longer
contains its thumb, does not report a stale position check, and the
replacement viewport can still scroll with the same controller.
