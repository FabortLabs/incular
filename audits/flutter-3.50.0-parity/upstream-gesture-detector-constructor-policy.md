# GestureDetector constructor assertions versus native composition

The pinned Flutter debug tests at :1164 and :1187 both passed.
They require the descriptor to reject pan with scale, or pan
with both directional drag recognizers, before it can mount.

The native counterparts actually mount both configurations and
verify that the detector's colored child paints. Both are recorded
as paired mismatches: Incular accepts these descriptors and leaves
recognizer decisions to the arena. The existing native public API
test already uses a single detector with both pan and scale.
This audit does not add a rejecting assertion that would break
that composition, and accepting the descriptor is not a claim
that all its callbacks win on the same pointer contact.

```sh
cargo test --locked -j1 -p incular-runtime --test flutter350_gesture_detector_constructor_policy -- --test-threads=1
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/gesture_detector_test.dart \
  "RawGestureDetectorState's debugFillProperties error control test constructor redundant pan and scale" \
  "RawGestureDetectorState's debugFillProperties error control test constructor duplicate drag recognizer"
```
