# Multi-view ownership, metrics, painting and input

All six pinned `rendering/multi_view_binding_test.dart` cases pass.
Three pair: live-view enumeration follows insertion and removal;
the 400×600 / 2.5 view changes to 100×100 logical pixels when it
receives 300×300 / 3 metrics, without touching its neighbor; and
semantic Copy and Tap go to the addressed live view only. The
native semantic test uses real mounted callbacks and a platform
semantic projection, and rejects an unknown view.

The global compositor comparison remains partial. The native host
independently draws both live views, then one and then none as they
close; this is not Flutter's single global compositor callback.
The separate hit-query and registration checks below pair the other
previously open cases.

All eighteen focused native window, semantics and input cases
passed. These tests dispatch simulated native events to application
windows and do not open actual desktop windows.

## Read-only hit testing in one native view

The unchanged `rendering/multi_view_binding_test.dart:147` case passed.
Flutter routes two identical logical coordinates through their
respective RenderView roots, adding a binding entry even when a
view ID is unknown.

Incular now exposes `Application::hit_test_in_view` over its retained
pointer geometry. The mounted test finds a target at the same
origin in each window. A second position is outside the first
window's layout but inside the second and correctly hits only the
second. An unknown or foreign owner has no result, and a closed ID
still has no result after its slot is reused. The query never sends
a tap or changes focus. A miss in a live window remains distinct
from an invalid window ID.

This is a paired ownership difference: Incular returns that
window's retained hit result without a synthetic global binding
entry. The 20 focused native binding and collection tests passed.

## Invalid registration changes keep the previously attached view

The unchanged `rendering/multi_view_binding_test.dart:30` original
passed. Flutter refuses to add the same render root twice, refuses a
different root claiming its view, and refuses to remove unregistered
roots. The valid root stays registered until it is explicitly removed.

Incular allocates native WindowIds itself, but a declarative
ViewCollection can still mistakenly repeat a ViewId. Previously,
rejecting a bad update replaced the whole collection with an error
widget and closed the valid auxiliary window. A mounted collection
now reports the invalid update and keeps its last valid snapshot.
This applies to both a root collection and an anchored side
collection. An invalid initial snapshot still has no children to
retain and attaches no new views.

The native test attempts both duplicate forms against a working side
view. Its window ID, mounted content and paint survive both attempts;
no native create or close command is emitted. The invalid anchored
update also keeps both side windows and the surrounding body's
primary focus. The unknown and stale native close controls remain
false, and the deliberate valid removal still retires the view.
This is a paired registration difference, not identical imperative
assertion or engine binding APIs. All 27 focused native binding,
collection, and retirement tests passed.

## Late native frame reports

An authored native regression submits redraw, present, skip and timing
reports after a window closes and its slot is reused, and for a foreign
application's primary window. The baseline inflated each application-wide
scheduler total by two even though neither window was valid. Late metrics
also used frame IDs without producing timing samples. All three host
report methods now resolve the live generational record before mutating
accounting. The next valid frame gets the next consecutive timing ID.

The scheduler timing and multi-view targets passed (12 tests). The
performance target passed 10 of 11 controls; its existing tiny signal
update guard also reported five rebuilds without this fix, as verified
separately on the parent commit. This host-only regression adds no
pinned registration-site credit.

## Current branch performance guard

The earlier five-rebuild failure no longer reproduces on the parity
branch based on the performance commits. All twelve focused
`performance_contracts` cases pass. The strengthened guard changes
three subscribed leaves twice at both 1,000 and 10,000 siblings:
each real change reaches exactly three existing render objects
without revisiting their large sibling list. Equal writes leave
the following frame at zero build, layout and paint work. The
separate root-driven fixture still distinguishes its expected five
descriptor updates. These are structural checks, not a wall-clock
benchmark or additional Flutter registration credit.
