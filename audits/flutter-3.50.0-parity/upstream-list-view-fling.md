# An open ListView advances on every fling frame

Flutter's unchanged `widgets/list_view_fling_test.dart:12` and its
native mounted counterpart passed. A list of ten-pixel rows with no
declared end receives fifty four-pixel touch advances over a
200-pixel gesture at 1,000 pixels per second. Native coverage sends
the real timed pointer samples and pumps on the same input cadence.

The controller is exactly at 200 pixels upon release. Kinetic motion
is active after the release frame, then every 20 ms frame advances
strictly beyond its prior offset until the activity becomes idle.
The native check also requires more than one kinetic frame and a
finite settle time so an empty callback loop cannot satisfy it.

```sh
cargo test --locked -j1 -p incular-runtime --test flutter350_list_view_fling -- --test-threads=1
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/list_view_fling_test.dart "Flings don't stutter"
```
