# RawTooltip hover handoff

Both exact registrations passed in pinned Flutter 3.50.0
`packages/flutter/test/widgets/raw_tooltip_test.dart`:

- Line 889: a cold hover first waits all 700 ms. Moving straight to
  the next target on that display frame shows its bubble immediately
  and removes the previous bubble.
- Line 952: one or more rapid reentries before the scheduled hide
  keep the tooltip visible. A later uninterrupted exit settles it.

Native runtime tests replay pointer events against the mounted
overlay and confirm measured element presence, not just controller
flags. Further controls preserve the delay after a stale registry
entry, preserve independent mouse-device ownership of another
tooltip, resume an in-flight reverse on pointer reentry, and check
the immediate Rust builder's same-packet exit. These additional
controls are not extra upstream credit. 39 focused native checks
passed, including the animation, trigger, placement and Escape suites.

## More than one mouse over the same target

The authored Flutter probe uses distinct mouse device IDs (separate
pointer IDs alone would still describe one mouse). All three pinned
scenarios pass. Entering with a second mouse restarts the pending hover
wait, leaving with the first mouse does not cancel it, and leaving with
both cancels even an in-flight wait. If the popup is already visible,
only the last mouse can start the dismissal timer. This applies with
immediate and delayed dismissal.

The two new mounted native regressions failed before the repair. After
the repair they cover the same deadlines and actual popup mounting,
including the Incular immediate builder as a control. All eight native
handoff cases passed. The authored scenarios do not inflate the upstream
registration count.

## Nested targets and popup-edge hover

A mounted regression reproduced two nested tooltips staying open when
one pointer crossed into the inner target. Tooltip mouse annotations now
prefer the actual innermost hit without changing opaque hit blocking or
discarding ordinary mouse regions. The nested fixture also exercises
return to the outer target, final exit, and direct entry into both
anchor bounds. The popup is shifted away from the anchors in that
fixture so the test measures their annotation order rather than a
separate hit on the bubble.

The original :1046 popup-top-left hit was checked independently with
a popup whose leading edge is outside its anchor: the popup alone keeps
the tooltip alive for another day, then the final exit settles the
dismissal. Other mounted checks verify no trigger callback on hover,
stationary dismissal through dismiss-all, default and explicit
dismissal deadlines, and delivery to a surrounding ordinary MouseRegion.

All seven originals ran in pinned Flutter (:1046, :1110, :1823,
:1866, :2023, :2070, :2228). All 21 focused runtime tests passed for
nested input, prior hover handoff, and position/delegate behavior.

## Disabled tooltip control and older lifecycle checks

The stale lifecycle failures were investigated rather than skipped.
The placement test now distinguishes the pinned center-based viewport
policy from Incular's explicit follower-edge policy. The replacement
builder test checks the old and new glyph colors and semantic labels
independently of platform font wrapping.

The cold-hover fixture also exposed a real disabled-controller bug:
a disabled tooltip could claim it was open even though there was no
popup, and then waive another tooltip's hover timer. A disabled mounted
descriptor now rejects controller triggers, clears open state, and
stays closed if re-enabled until a new show. The positive checks still
cover tapped and hovered tooltips. All 23 lifecycle cases plus 10
ordinary MouseRegion checks passed. No upstream registration was
added for Incular's enabled/disabled extension.
