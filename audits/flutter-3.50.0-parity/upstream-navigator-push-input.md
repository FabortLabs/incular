# Pointer input between Navigator push and the next build

The unchanged Flutter 3.50.0 navigator registrations :544 and :659
both passed. A push blocks a new tap on a previous route even before
the next build. It also cancels a contact that was already down on
the previous route, so releasing that contact cannot activate it.

Both mounted native controls originally logged ["left", "right"]
during the interval with the old geometry still mounted and the new
route already current. The mounted outlet now fences input by the
route it actually built. A new contact on that stale route is
absorbed before widget callbacks. Contacts already routed through
that outlet receive Cancel pending the next build, and their later
physical Release is discarded. No global pointer freeze is used.

The mounted listener sees exactly one real Cancel before the held
contact is released. An unrelated opaque sibling still receives taps
during that interval, and the new page receives input after it
mounts. An out-of-band push cancels the pending old contact even when
the app presents before any further pointer event. The two unchanged
originals, four native cases, and 32 focused pointer, route-result,
router-back and tap-region controls passed.

The named-route `WidgetsApp` controller originally had the same
pre-build tap leak. It now uses the same mounted boundary as a
`RouteOutlet`. The boundary absorbs during hit testing rather than
discarding the event after testing; a translucent listener in another
subtree can still see the new contact on its own path. The mounted
named-route and translucent-sibling regressions plus 39 nearby controls
passed. These supplemental checks do not add original scenario credits.

## Popup input on the departing route

A supplemental Flutter 3.50.0 probe, `navigator_portal_input_test.dart`,
mounts and opens a real OverlayPortal on a page, then replaces the page
while a touch is held on the popup. Flutter sends one Cancel, rejects
new contacts both before build and during the old page's 150 ms exit,
and removes the popup after the replacement settles.

The native view-space popup received an ordinary tap but did not receive
Cancel when the route was replaced. Its projection skipped the declaring
route's hit-test ancestors. Popup input now retains the logical navigation
fences in its hit path and honors ancestor IgnorePointer and AbsorbPointer
without reapplying ordinary layout bounds. One native regression and
43 nearby portal, paint and navigation controls passed; this authored
variant adds no original scenario credit.

## Immediate push and pop

Unchanged Flutter :2795 passes. In the mounted named application test a
real tap opens `/A` and immediately backs out. Navigation notifications
arrive in that order. The original page has the same element after a
frame and one second, and the temporary page did not mount. A direct
outlet observer also sees the initial route with no predecessor, then
the temporary route with the root as its predecessor, then the root
again.

The supplemental Flutter probe
`navigator_immediate_pop_input_test.dart` additionally verifies that
Cancel still reaches a held contact, the old geometry rejects another
new contact, and tapping works again after a frame. Native originally
observed zero cancellations because the top route ID returned to its
prior value. The navigator now records a monotonic input generation
on committed top-route changes; layout/presentation settings alone
do not advance it. The native case and 39 adjacent checks passed.
