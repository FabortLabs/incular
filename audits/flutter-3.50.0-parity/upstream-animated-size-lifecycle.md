# AnimatedSize controller lifetime and moving children

Four focused pinned Flutter registrations passed. The native size controller
continues a width-only change to 150×100 at 100 ms and preserves the ongoing
100→150 animation and node identity when a globally keyed subtree moves
between siblings. Those two are paired.

## Observing the mounted size phase

The exact unstable-child (:166) and idle-child (:276) originals pass.
The native mounted inspector now reads the real retained size phase.
At the same logical clock samples as Flutter, the resumed tween visits
Stable → Changed → Unstable, hard-follows the child through 150 and
200, settles to Stable at 200, then moves from Changed to Stable while
animating a sudden smaller child via 150 to 100. The idle control stays
Stable and not animating for every one of 20 samples. Inspection
does not create a ticker, and rejects foreign-tree and retired
addresses instead of reading a new element with the same slot number.

Unmount previously left a controller live if an inspector or another
descriptor held a handle. It now explicitly disposes the controller, confirms
a second disposal is rejected, and leaves independently mounted copies
running. Dropping the entire tree releases it as well. Both unmount tests
failed before the fix. The original Dart controller diagnostic is partial:
the native curve is a value, not a second inspectable animation object,
and the duplicate-disposal wording is checked without the Dart object dump.

All 24 focused native AnimatedSize tests passed.
