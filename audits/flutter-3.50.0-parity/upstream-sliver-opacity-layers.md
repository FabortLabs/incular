# Sliver opacity composition and retained layers

All seven exact pinned `rendering/proxy_sliver_test.dart`
registrations passed. The native fixture mounts the matching one-box
sliver in a real viewport and verifies no source draw or generation
for zero opacity, a visible byte-128 source for half opacity, and
visible byte 255 for the opaque case. Changing a child's paint in
a live viewport updates its source generation without replacing
the static or animated half-opacity layer.

These registrations contain one sliver box each. A sliver producing
several retained boxes currently wraps the boxes individually;
group compositing when they visually overlap is outside this claim.

## Overlapping static sliver children

An authored pinned Flutter raster probe measured alpha 128 at a
half-opacity sliver's isolated and overlapping pixels alike.
Incular originally submitted two separate half-opacity groups, which
could darken the overlap. It now supplies one retained scope for
consecutive rows, with clip and opacity scopes nested in source order.
A zero-opacity scope still follows the appropriate semantics policy;
revealing it retains the existing children.

The narrow-viewport regression also exposed staging measurements
temporarily reparenting pictures out of their retained scopes. Final
layout now assigns those parents once, so clipping cannot cull a
newly revealed picture on stale bounds. Forty targeted native tests
passed, including the overlap, nested order, and reveal at viewport
sizes 10 and 100. This fixes static sliver opacity; the animated
siblings' multi-row scope remains open. The authored result adds
no original registration credit.

The Flutter `SliverFadeTransition` animation and
`SliverAnimatedOpacity` implicit tween now also submit a shared
scope instead of attenuating each row. The pinned raster probe
runs both control paths and gets alpha 128 in each overlap.
The native animation test changes half opacity to three quarters
under the same scope and source generation. The public
Incular-specific direct opacity controller keeps its existing
per-row update path. No extra original registration is credited.

## Automatic row retention under each sliver fade wrapper

Three pinned authored cases wrap the same keyed fixed-extent row at
alpha 0.5 in static opacity, a direct fade transition, and implicit
animated opacity. An automatic keep-alive request retains the original
row while it is outside the cache. The same row returns on scroll
back, and releasing its request while parked disposes it without
another scroll.

The two native control wrappers already matched. The implicit wrapper
lost the row on the first jump because it did not send the retention
request to its child sliver. It now forwards the unchanged row, grid
tile and retention source. The mounted test verifies the original
element survives and does not publish semantics while parked, then
retires when its last request is released. All three pinned authored
cases and 25 focused native checks passed. No original registration
credit is added.

## A faded lane keeps its measured cross-axis extent

The pinned authored cross-axis group has a 300-pixel viewport and two
150-pixel flex allocations. The first, wrapped in SliverAnimatedOpacity,
reports its child's 100-pixel constraint. In both axes the next lane
starts at 100, but still measures its 150-pixel allocation.

The native fade retained the first child's actual 100 pixels but lost
the explicit extent it reported to the group, so the sibling started
at 150 and left a 50-pixel gap. The wrapper now forwards the measured
extent without modifying group flex or alpha. Both pinned orientations
and 27 focused native checks passed. This authored comparison adds
no original registration credit.

## A fade preserves the list collection size in accessibility

The pinned static- and animated-opacity probes both publish one
12-item scroll collection and preserve the first rendered row's
index 0. Native kept the row's index but lost its known collection
size with the implicit fade. The wrapper now forwards its delegate's
count; the same mounted row reports index 0 and size 12 through either
opacity path. Both pinned controls and 17 focused native checks
passed. This verifies the semantic graph, not a physical screen
reader's spoken wording, and adds no original registration credit.
