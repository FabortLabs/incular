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

## Interaction when a hidden thumb is revealed

Both original pinned registrations (1361 and 1410) and two authored
controls passed in Flutter. In the first scenario, the initially hidden
interactive scrollbar resolves the primary controller, but the child
has a different explicit one. Missing attachment is not reported on a
metrics update or at first layout. After a real 20-pixel touch drag,
Incular reports the same missing-position message and advice on the
following frame. It does not flag a noninteractive bar or a bar whose
primary controller owns the dragged viewport. The default listener
observes the existing notification route without adding a widget
wrapper; ordinary scrollbar painting still reads the attached position.

The multiple-position case has a remaining timing and ownership
mismatch. Incular gives a controller one live metric writer and rejects
the second view at initial layout; Flutter temporarily holds both
positions and rejects the configuration only when the drag starts to
reveal the scrollbar. The native fixture exercises two mounted mobile
primary candidates and verifies the two distinct owners in the early
error. Changing diagnostics alone cannot close this gap.

The 42 selected native mounted controller, pointer, and notification
checks passed.
