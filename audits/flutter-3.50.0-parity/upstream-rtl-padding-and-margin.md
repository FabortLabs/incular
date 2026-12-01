# RTL padding, margins, and retained direction changes

All four pinned `widgets/rtl_test.dart` registrations passed
(:9, :42, :56, :70). The native layout uses the same tight 800×600
fixture. A start-only Padding moves its child's x origin from 10 to
0 on a live LTR→RTL change. A globally keyed Padding retains both
its element and render object as it moves between physical insets
outside Directionality and logical insets inside RTL. Logical zero
is rejected without a direction, even with no child; a physical
zero remains valid.

The Container fixture verifies both child corners. Logical padding
and margins produce [10, 780] in LTR and [20, 790] in RTL. Physical
left padding plus a logical margin instead produces [10, 780] and
[26, 796]. Neither widgets nor renders are remounted on a direction
change. The old API only accepted physical values for these fields.

The fluent APIs and builders still accept physical EdgeInsets and
now accept logical or mixed geometry. Container struct literals can
convert physical padding and margin with `.into()`. Layout resolves
logical edges from inherited direction at the existing retained
Padding object, without imposing a scope lookup on the physical
path. DevTools renders the resolved geometry and keeps the
logical value distinct in the descriptor. These cases check layout
coordinates, not raster pixels.

Twenty-three focused native padding, animated-container, and
container checks passed.

The DevTools-enabled follow-up passed 28 focused tests across RTL layout,
logical box borders, inspection, and property editing.
