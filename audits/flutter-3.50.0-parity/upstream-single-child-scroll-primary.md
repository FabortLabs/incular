# SingleChildScrollView primary controller selection

All seven pinned registrations passed at lines 178, 233, 240, 247,
256, 270, and 286 in `widgets/single_child_scroll_view_test.dart`,
including all six platform variants (11 executions). Flutter leaves
the descriptor's primary argument unset by default. Its effective
controller is selected during mounting, not declared by the default.

Incular's box scroller previously always attached its local fallback
controller, unlike its sliver scrollers. The native tests reproduced
missing explicit-primary and mobile-default attachment. Rendering now
uses the shared selection policy: forced selection regardless of
platform, automatic vertical inheritance on Android, iOS, and Fuchsia,
and no automatic desktop or horizontal inheritance. Explicit local
controllers stay local.

The inherited controller is attached to the outer scroller itself;
the actual nested list receives an empty scope and cannot take over
that position. Changing the inherited platform rebinds the mounted
position and propagates the correct scope to descendants. PageStorage
restores and saves the selected controller's offset, rather than a
detached fallback. The declared option remains inspectable as None
for both axes and for an explicitly supplied controller. All 31 focused
native box and sliver primary-scope and scroll baseline tests passed.
