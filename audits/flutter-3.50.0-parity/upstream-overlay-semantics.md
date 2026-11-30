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
match the pinned case. The remaining logical parent is an opt-in
reproduced mismatch: the popup is currently a sibling rather than a
descendant of the anchor. This is not counted as a pair yet.

The :1096 exception is deliberately different in Incular: the native
test mounts a portal without a manual Overlay, verifies it receives
the owning view's 800×600 bounds, and paints its real popup once at
the requested location. The implicit view surface is an Incular
extension, not a match to Flutter's missing-Overlay error.
