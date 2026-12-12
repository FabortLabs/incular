# Image provider swaps and zero-area completion

Five exact pinned originals in `widgets/image_test.dart` passed. The
native checks use the retained widget tree, real layout, and emitted
image paint commands. While a deferred provider is pending it emits no
image. The first successful frame paints its actual handle. Replacing
the provider clears that handle immediately by default, or retains it
until the replacement completes if gapless playback is enabled. Both
behaviors are exercised with a GlobalKey on the parent and with the
key directly on the image. Neither placement remounts the keyed element,
and a different replacement handle reaches paint when ready.

A deferred 10 × 10 image mounted in a zero-area slot stays at zero
size before and after completion and after the shared cache is cleared.
The ready handle does not emit a zero-area image paint command.
Seventeen focused provider-image tests passed. These are layout and
paint probes, not GPU pixel goldens.
