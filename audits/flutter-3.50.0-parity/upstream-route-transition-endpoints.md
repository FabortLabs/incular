
# Mounted route transition endpoints

Pinned originals `routes_test.dart:546,599,1321,1378,1431` passed.
Incular has the same strict endpoint: a reverse run still presents the
same keyed content at exactly 300 ms (default) or 150 ms (custom)
and retires it at the next 1 ms checkpoint. Native comparisons check
actual paint for the keyed box, accessibility visibility for the
text, and the mount and animation state, not just configured
durations. The predecessor is genuinely covered when the opaque
page settles and visible again after exit.

A push interrupted at 200 ms of a 300 ms forward run reverses from
its current composited opacity, without a frame that jumps toward
either endpoint. With a 150 ms full reverse duration, its partial
run keeps the content at 100 ms and removes it at 101 ms. All five
native fixtures passed without modifying the transition driver.

## Secondary animation before and after removal

Pinned originals `routes_test.dart:655,710,934` passed. Native mounted
checks verify the predecessor tracks the actual successor's controller
through a regular pop, then detaches to a controller-free dismissed
animation. Immediate removal detaches in its first frame and preserves
the predecessor's visible content without reversing the removed route.
A stack of two initially created routes is already linked on its first
frame and the predecessor's sample reaches 0.9 after 30 ms of the first
reverse, matching the actual outgoing primary animation.

All eight native transition cases and the immediate-removal paint
control passed. Interrupted replacement and train-hopping are tracked
separately and are not implied by these checks.
