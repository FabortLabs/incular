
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
