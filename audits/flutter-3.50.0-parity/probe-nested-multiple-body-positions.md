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

The pinned and native animation fixtures agree on the 100 ms command:
after 50 ms the header moves from 60 to 90 and the body offsets are
35 and 70. At 100 ms the header is at 120 and both bodies reach zero.
When the header is already at 120, the body offsets still animate and
completion remains pending until both finish.

These are authored fixtures; neither adds an original Flutter scenario
to the parity count.
