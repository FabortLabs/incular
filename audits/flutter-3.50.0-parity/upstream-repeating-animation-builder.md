# Mounted repeating animation builder

All eight unchanged registrations in Flutter's
`widgets/repeating_animation_builder_test.dart` passed. All eight
Incular mounted runtime counterparts also passed using controlled
frame timestamps. They verify:

- A 100 ms repeat starts at zero, is 0.99 at 99 ms, and restarts at
  0.5 halfway through the next cycle.
- Reverse mode reaches exactly 1 and then produces descending values.
- Pausing at 50 holds through two seconds without advancing.
  Resuming continues from the same value rather than resetting.
- Equal integer endpoints still invoke the builder on a tick.
  A two-segment sequence with equal endpoints still produces its
  nonzero intermediate values and returns to zero at the repeat.
- The supplied text child reaches the builder and remains the same
  mounted element after a tick, with actual painted glyphs.
- An ease-in curve without endpoints advances and then wraps.
- A zero-area builder keeps zero layout dimensions through its ticks.

The native runtime starts these from one mount frame, without an
extra warm-up frame to hide a late first tick.

```sh
cargo test --locked -j1 -p incular-runtime --test flutter350_repeating_animation_builder -- --test-threads=1
```

The Flutter runner selects the eight exact names listed in
`upstream-dispositions.tsv`, each prefixed with the
`RepeatingAnimationBuilder ` group name, at most five per call.
