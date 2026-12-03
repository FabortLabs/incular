# Overlay accessibility and implicit host behavior

All three unchanged Flutter registrations (:280, :1096, :3060)
passed. The native :280 counterpart checks the actual phase boundary:
the manual overlay is clean after semantic publication. Changing the
live popup label queues an update before semantics, when the old label
is still published. After the semantics pass, only the new label is
visible at the same semantic identity and pending work clears.

The native :3060 geometry comparison originally put BBBB at y590
with its bottom-aligned anchor, even though the popup was painted
at y0. Semantic collection now switches to the actual overlay paint
coordinate space at an independently placed root. The logical label
order and bounds, and their desktop accessibility projection at 3×,
match the pinned case. The semantic popup now follows its anchor as
a logical descendant. This leaves painted point dispatch under the
actual overlay host, where activating BBBB at (3,3) succeeds even
though the anchor's bounds are near the bottom of the view. The
original excludes web; a separate mounted browser probe verifies
that Chrome keeps DOM siblings and uses an ordered aria-owns link,
which is removed when the popup closes. Forty-one native controls
and the actual browser probe passed.

The :1096 exception is deliberately different in Incular: the native
test mounts a portal without a manual Overlay, verifies it receives
the owning view's 800×600 bounds, and paints its real popup once at
the requested location. In the strengthened fixture, the declaration
is inside the original's 50-pixel box: the popup takes a real hit beyond
that box, then stops painting and taking input when its controller hides
it. The implicit view surface is an intentional paired difference, not
a match to Flutter's missing-Overlay error.
