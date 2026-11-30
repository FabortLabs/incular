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
