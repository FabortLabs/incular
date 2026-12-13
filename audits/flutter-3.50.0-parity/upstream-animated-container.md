# AnimatedContainer

Eight pinned `widgets/animated_container_test.dart` scenarios passed with
native equivalents: one-line diagnostics, no redundant active ticks on
identical targets, the exact RTL padding and alignment samples, a second run
that changes height without disturbing width, the physical transform pivot
samples, the default/no-clip to antialiased paint transition, and zero-area
layout after settling. Incular checks its own retained ticker count, not a
Dart callback queue. The original decoration control at :27 also passed.
The native comparison retained the keyed render object at 800×600,
painted exactly one full-size green fill at mount and when updated, then
exactly one blue fill after one second. The mounted diagnostic and
full-frame comparison are below.

Two supplemental Flutter tests change direction 50 ms into a 200 ms run.
Flutter resolves the *current* logical tween value immediately with the new
direction: alignment moves from x=175 to 525, and the transform-pivot
case moves from x=362.5 to 387.5. Incular previously stayed at x=175 and
x=362.5 respectively on that update frame and retargeted the animation.
Keeping both tween geometries directional until rendering restores those
positions, the original midpoint and finish, and one end callback on the
first frame past 200 ms. The target element is retained throughout.

The targeted container comparison passes eleven native tests. The separate
implicit-animation integration target verifies the shared animation state.


## Mounted fill and diagnostics throughout a retarget

The unchanged original `widgets/animated_container_test.dart:27` passed
again. The pinned authored capture and the required WGPU Vulkan test
agree on every pixel in four 800×600 frames: green at mount, green at the
retarget, RGB (0, 128, 128) after 100 ms and blue after settling. There is
no border, gap or outline during the transition, and the render object
and bounds stay the same.

The mounted native diagnostics now expose the position and actual
solid decoration ARGB at the time of inspection. An earlier snapshot
retains green while a new snapshot reads the live tween and then blue
on the same decorator. The native childless Container uses one
fractional-size child rather than Flutter's zero-padding, LimitedBox and
ConstrainedBox chain, and does not invent a Dart image configuration for
a solid fill. This is the explicit diagnostic representation difference
for the original, not a pixel or geometry discrepancy.

The WGPU test and 19 focused widget diagnostic and animation checks
passed. The authored mid-tween raster adds no extra registration.
