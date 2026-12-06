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
failed before the fix. The focused native lifecycle and size tests passed.

## Disposing the mounted controller

The unchanged `widgets/animated_size_test.dart:456` passed again. The
native application fixture holds the actual controller before unmounting
the widget and verifies disposal through the same identity. A second
disposal yields the complete message, including the original controller
at dismissed value 0.000, paused and disposed. The structured property
returns that same controller, not a stale or replacement reference.
Rust does not print Dart's object hash, and its curve is a value rather
than a second independently disposable Dart animation object. These are
explicit representation differences, not unverified controller lifetime.

The authored in-flight fixture reaches a 150×150 box halfway through a
100→200 transition and unmounts at controller value 0.5. Neither runtime
ticks or invokes the completion callback on later frames. Flutter
also verifies that its curve adapter is disposed; the native test
independently verifies the controller releases its live captured
listener. All 18 cases in the focused AnimatedSize target passed. This
authored probe does not add another original registration.
