# Repeated portal visibility preserves the live semantics graph

Pinned original `widgets/overlay_portal_test.dart:3348` passed.
The mounted native comparison uses two sibling portals with
explicit semantics children, a nested overlay, and an exclusion
boundary around the changing portal. Over two complete open/close
cycles its popup is present exactly while visible and the sibling
semantics label remains attached.

The fixture follows the published child edges from the single
explicit container. All live semantic nodes remain reachable
once, with no orphaned or multiply attached node on either cycle.
Seven focused native portal comparisons passed. The other pinned
offscreen portal cases (:3215 and :3269) also ran, but exercise
scroll retention rather than this repeated visibility invariant.
