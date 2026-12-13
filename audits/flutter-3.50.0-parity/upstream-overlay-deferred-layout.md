# Overlay portals created during layout

Five selected originals in `widgets/overlay_portal_test.dart`
passed. The Incular runtime matches :958, :992, :1039 and :1391:
a portal can open in a LayoutBuilder, a nested portal can be
inserted into an already open one, positioned parents are safe
when both controllers open in the insertion frame, and changing
a layout constraint can mount and remove a portal in that frame.
The native probes check real popup sizes, attachment and cleanup
rather than just verifying that no exception was thrown.

## Deferred full-view layout

The :1124 and :1245 originals also passed. The former now
pairs with a full-view overlay rather than an anchored popup that
may intentionally take more than one measurement. With 50 fixed
ancestors, independent invalidations of both branches call the
overlay's LayoutBuilder exactly once per dirty frame, at 800×600,
and only after the anchor has finished measuring. The clean next
frame does not run it again. Showing and dismissing a full-view
overlay calls its LayoutBuilder once total, leaves an unrelated
sibling's layout count at one, and leaves the mounted root clean.

Before the fix, the declaring stack measured the popup at 12×12
with missing anchor geometry and then measured it again at
800×600. The full-view popup now participates only in deferred
overlay layout; its local invalidation stops at the popup itself.
A portal first discovered in that pass is laid out and clickable in
the very same frame, and dismissing its controller removes that
hit target. The retained native accessibility suite also checks the
nested overlay's world bounds, order and actions. Regular anchored
popups keep their existing measurements.

A supplemental scrollable-overlay test dirties a tight viewport's row on
the same frame as the anchor. Before the fix the row saw anchor size
12×12, then 30×30 in two callbacks for the same revision. The viewport's
local layout boundary now waits for its popup's deferred layout, so it
only sees 30×30. Ordinary scrollable views still use their local layout
boundaries. This supplemental case does not add upstream ledger credit.

The two unchanged GlobalKey reparenting registrations (:2022 and
:2105) passed. In the native comparison, reversing three already
mounted manual entries preserves the keyed anchor and runs its
independently dirtied popup exactly once, after the anchor observes
the new revision. Moving the portal from the 50-level branch into
the shallow third entry records no callback in the departed branch.
The new branch sees the anchor's current revision on its only
callback. The mounted renders are clean and an idle frame does
not run either callback again.

The unchanged :1850 and :3493 registrations passed. A real removal of
the first manual entry releases its hidden portal's controller, which
attaches to the replacement in the same frame and can subsequently
show only the new popup. Replacing a KeyedSubtree wrapper while
independently dirtying its popup retains the keyed anchor and the
popup element, produces one new layout callback, and leaves exactly
one live surface. The following unchanged frame does no extra work.
Nineteen focused native layout and controller cases passed.

All six unchanged Swapping registrations (:2464, :2525, :2591, :2657,
:2732 and :2781) passed. Native tests use a real single-child layout
delegate's child-position callback as the layout counter, not a
widget name or a declaration rebuild. They move the same two keyed
boxes between a base entry and a popup, between two popups, and
between an anchor and its popup. Each runs with ordinary and
layout-built portal declarations. Both box identities survive both
directions; their layout counts follow [1,1], [2,2], [3,3], and a further
idle frame does not add layout work. All six native cases passed.
