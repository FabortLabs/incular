# Platform view focus observers

The original Flutter 3.50.0 binding cases at :479 and :1123
both passed. Incular forwards the focused native window identifier,
state, and handoff direction unchanged to its view focus observers.
In the mounted two-window test, a forward focus event reaches the
primary, a subsequent backward event reaches the secondary, and the
unrelated root neither rebuilds nor acquires focus. Unsubscribing
stops further delivery, and a stale window generation cannot address
its replacement.

A failing observer was already isolated, but the native red control
found that the framework error handler saw nothing: the dispatcher
only traced the failure. It now reports the failure through the
structured error path while retaining delivery to the next observer.
The test verifies one report, in sequence between the failing and
receiving callbacks, with the same event at the second callback and
the platform focus change still applied. All 16 focused native tests
passed, including view entry, view focus requests, and WidgetsApp's
retained focus scope.
