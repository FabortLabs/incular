# Mounted GestureDetector arbitration and device updates

Seven unchanged pinned registrations and their native runtime counterparts
passed. Native tests dispatch actual pointer down, move, and up samples
and check the callbacks after each phase.

- An uncontested vertical drag starts on down, consumes a one-pixel
  move, and ends once. Two successive contacts can reuse pointer ID 7
  while the vertical and horizontal recognizers compete; only the
  vertical path fires, and both 40-pixel moves are delivered.
- A pan consumes the complete (20, 30) diagonal and ends normally.
- A mouse-only detector ignores a stylus. Rebuilding the same detector
  for stylus rejects mouse and accepts stylus; removing the filter
  accepts even the unknown device kind.
- A standalone double-tap completion callback works without a down
  callback, and a standalone double-tap-down callback works without
  a completion callback. At the pinned 40 ms minimum the down-only
  callback runs at the second down; the completion-only callback
  waits for release.

The seven native cases and eight adjacent mounted drag/double-tap
controls passed. This batch does not claim the separate diagnostics
or recognizer-replacement assertions in the original file.

```sh
cargo test --locked -j1 -p incular-runtime --test flutter350_gesture_detector_arbitration -- --test-threads=1
```

Use the exact names from `upstream-dispositions.tsv` with the pinned
runner, including the `DoubleTap ` group prefix for the last two.
