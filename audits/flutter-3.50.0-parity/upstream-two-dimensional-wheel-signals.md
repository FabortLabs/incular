# Mounted two-dimensional scroll wheel input

Before the fix, the mounted scroll view showed scrollable cells on both
axes but never registered a wheel signal. Both native regression cases
failed at the first in-bounds wheel event. A bare viewport remains a
layout object and does not claim wheel input on its own.

The authored pinned Flutter probe uses the actual
`TwoDimensionalScrollable` to verify signal resolution: with an
in-bounds diagonal sample the inner horizontal position wins, a
vertical-only signal moves the outer position, and a blocked horizontal
position lets the vertical position claim the next diagonal sample.
The native mounted regression now exercises the same offsets. It also
verifies physical reversal, mouse axis flipping, hit testing on a
scrollable with no cells, and the existing separate distance-routing API.
Changes use each axis's live metric lease and preserve listener
arbitration and the one-winner discrete signal rule.

Three native 2D regressions and the existing wheel-arbitration,
wheel-basics, and reversed-grid hit tests passed. All tests were run
with one offline Cargo job and single-threaded test binaries. The
authored Flutter probe does not add to original-case coverage.

## Inherited physics on each mounted position

The authored pinned `two_dimensional_inherited_physics_test.dart` uses
actual wheel packets before and after rebuilding the same grid.
An ambient NeverScrollable policy blocks both axes without blocking a
programmatic vertical jump to 10 px. An explicit AlwaysScrollable
horizontal policy admits 60 px while the vertical remains at 10;
removing the ambient restriction allows the next 35 px vertical
wheel, leaving the offsets at (60, 45).

The native grid formerly consumed the first horizontal wheel under
NeverScrollable. Both positions now resolve ambient physics separately
and compose their explicit rules on top. A mounted scrollable's
explicit model settings are honored when there is no explicit
low-level viewport override, preserving the latter's established
precedence. The bare viewport is still a render-only wheel surface.
Native checks compare actual wheel acceptance and offsets and verify
both controller attachments remain identical throughout. All 34
focused native widget and runtime tests passed. The authored case
does not change the upstream registration count.

## Independent axis overrides

The authored pinned `two_dimensional_axis_boundary_test.dart` mounts an
explicitly clamped horizontal position inside an ambient bouncing
`ScrollConfiguration`. Three 30 px touch moves into each leading edge
leave horizontal at 0 and put vertical at -44.079 px while held. Both
positions finish at 0 after release. The previous native two-axis setter
could only clamp both or bounce both; the clamping control left vertical
at 0 instead.

Native `set_axis_physics` updates or clears one axis without masking the
other's inherited policy. The viewport's explicit low-level override is
applied only to its own axis. The mounted wheel fixture checks override
precedence, clearing back to inherited blocking, and unchanged axis
controller attachments. Neither authored fixture adds upstream
registration credit.

The pinned touch probe and all 19 focused native contact, wheel, scope,
and reveal tests passed. Documentation lint and type checks could not
start because the cloud checkout has no local Biome or TypeScript tools.
