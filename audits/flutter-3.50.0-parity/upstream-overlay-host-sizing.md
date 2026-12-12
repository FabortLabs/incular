# A portal inside a shrink-wrapped manual Overlay

The unchanged :626 original and the native mounted control both succeed:
an eligible sizing entry with a 40×40 anchor gives its unbounded Overlay
an actual retained size of 40×40, even while its portal is open.

The eight Flutter controls generated at :668 all passed. They cover
bounded and unbounded hosts, ordinary and layout-built portals, and
tight and loose anchor constraints. All eight corresponding native
controls also passed. The popup opens at 100×100, resizes to 200×200,
hides and reopens at the new size without changing the 40×40 anchor.
The layout builder sees the anchor position relative to that overlay,
not relative to the view, and the root is clean at the end of layout.

Before the fix, the 100×100 host measured correctly but its ordinary
popup was 0×0 at the anchor's lower edge. A layout-built popup used the
whole view instead. An in-view portal now defers layout to the measured
manual Overlay in the same lookup/view scope. Default contextual
view overlays and the intentional Auto/native transient path are not
redirected to a manual Overlay by this change.

An authored Flutter reference and a mounted native test check a
translated and nonuniformly scaled host. The builder sees the exact
anchor matrix (45,45,123) relative to a 100×100 overlay. Paint and
bounds reach the same view rectangle (160,118,24,15); pointer events at
(164,121) arrive near the local position (2,2). The transformed host
case is supplemental, not an extra upstream registration.

The same transformed reference was expanded with two adversarial
hit-test controls. The painted rectangle does not change in either.
When a tight ancestor wraps the transform, it blocks the pointer at
(164,121) despite the visible popup. When transformHitTests is false,
the popup accepts the layout position (72,74) and declines its painted
position. The old native path missed the valid layout hit and accepted
the blocked painted hit. It now follows the measured overlay's actual
hit ancestors for both routing and local event coordinates. All three
authored Flutter cases and 71 focused native controls passed.

The unchanged :1462 original also passed. Two nested manual Overlays
resize from 100×100 to 150×150 while a 50×50 anchor remains unchanged.
Both the independent base-entry LayoutBuilder and the ordinary portal
popup's LayoutBuilder observe exactly [100×100, 150×150], once per
dirty frame. The popup stays mounted, both hosts and branches are
clean after layout, and the next unchanged frame does no extra work.
