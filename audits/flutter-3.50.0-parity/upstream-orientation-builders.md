# Layout orientation versus device orientation

All nine unchanged registrations in `widgets/orientation_builder_test.dart`
pass on pinned Flutter. They exercise conflicting device and local box
sizes, rotation by changing constraints or MediaQuery, zero-sized
children, and both builders in one mounted subtree.

Incular already determined OrientationBuilder from the maximum width
and height of the local constraints. The new DeviceOrientationBuilder
instead observes the nearest MediaQuery's orientation aspect. A
100 × 200 slot inside an 800 × 600 media scope is portrait for the
layout builder and landscape for the device builder. Reversing those
dimensions reverses the observations. Both builders still lay out to
zero when the slot is zero, and a media rotation can rebuild an existing
device builder without changing its local constraints.

Two authored Flutter controls and their mounted native counterparts
also pass. A device builder with a stable declaration does not rebuild
for text scaling or a size change within the same orientation.
OrientationBuilder prefers portrait at equal sides and when both
constraints are unbounded. Six native builder and nine MediaQuery tests
passed. This covers the inherited viewport contract, not physical
orientation sensor behavior or an operating system's auto-rotation.

```sh
r=audits/flutter-3.50.0-parity/run-reference-linux.sh
bash "$r" upstream widgets/orientation_builder_test.dart \
  'OrientationBuilder OrientationBuilder determines orientation from constraints' \
  'OrientationBuilder OrientationBuilder reports landscape when width > height' \
  'OrientationBuilder OrientationBuilder rebuilds when constraints change' \
  'OrientationBuilder OrientationBuilder does not crash at zero area' \
  'OrientationBuilder DeviceOrientationBuilder does not crash at zero area'
bash "$r" upstream widgets/orientation_builder_test.dart \
  'DeviceOrientationBuilder DeviceOrientationBuilder uses MediaQuery orientation' \
  'DeviceOrientationBuilder DeviceOrientationBuilder reports portrait when device is portrait' \
  'DeviceOrientationBuilder DeviceOrientationBuilder rebuilds when MediaQuery orientation changes' \
  'DeviceOrientationBuilder DeviceOrientationBuilder differs from OrientationBuilder'
bash "$r" probe device_orientation_aspect_test.dart
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_orientation_builders --test flutter350_media_query_from_view \
  -- --test-threads=1
```
