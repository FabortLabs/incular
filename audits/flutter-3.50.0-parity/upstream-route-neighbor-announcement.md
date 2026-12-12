# Route history announcements

Unchanged Flutter `navigator_test.dart:3332` passed. On the mounted
two-page stack, the first route is told it has no predecessor and
that /second is next. The second is told that / is its predecessor
and that it has no successor. Neither sees a pop announcement until
the navigator actually pops the second route.

The native route-level observer reports those actual neighbors. A
pop announces the removed successor immediately, without a redundant
next-null notification. A covered route's replacement or removal
instead changes the surviving neighbors, without a false pop
announcement. The snapshots are taken before observer or result
callbacks can reenter navigation. Two direct and 25 adjacent
native tests passed.
