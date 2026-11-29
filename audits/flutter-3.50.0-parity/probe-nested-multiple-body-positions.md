# Outer commands with multiple mounted bodies

The authored pinned Flutter fixture `nested_multiple_body_positions_test.dart`
mounts two bounded primary lists next to each other under one 120 px
header. Their separately seeded 70 and 140 px offsets both reset to
their minimum when the outer view jumps to 60 px. A third, independently
controlled list inside one primary body remains at its seeded 45 px.

The native mounted fixture reproduced `(60, 70, 140)` before registering
all primary body positions. It now reaches `(60, 0, 0)` in one command
without moving the third list. Scoped, weak registration doesn't change
the selected input target or retain detached bodies.

The reference also shows the 100 ms outer animation finishes after
both primary body positions return to their minimum. That assertion
still needs a native companion. This test is authored; it does not add
an original Flutter scenario to the parity count.
