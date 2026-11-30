# Scrolling and aborted Hero flights

Pinned :1349, :1453, and :1544 passed. With a mounted zero-cache
ListView, scrolling the destination by 25 logical pixels changes
the actual landing position from y=100 to y=75. A linear control
samples the retargeted shuttle at y=154.17 after 110 ms, and there
is no leftover shuttle after landing.

Scrolling 400 pixels evicts the landing element while a flight is
active. The existing shuttle follows the last known destination
instead of following the evicted child. Native paint still contains
the shuttle with fractional opacity partway through the fade and
no shuttle after the transition.

A second transition with a different tag aborts the previous
flight without stopping the new flight. For overlapping A→B
and B→C, native paint contains the fading AB shuttle and the fully
opaque BC shuttle independently. AB then disappears, and BC
settles at y=0 with no overlay. The three focused native checks
all passed using real scroll positions and renderer commands.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/heroes_test.dart \
  'Destination hero scrolls mid-flight' \
  'Destination hero scrolls out of view mid-flight' \
  'Aborted flight'
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_hero_scroll_abort -- --test-threads=1
```
