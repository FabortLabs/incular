# TickerMode around a mounted route

The unchanged Flutter 3.50.0 `navigator_test.dart:3290` passed. A real
ticker on the mounted route sees zero callbacks across four disabled
frames, zero on the build that enables it, then exactly one callback
on each of the next four one-second frames.

The native route previously emitted a value callback on the enabling
build. It applied the unmute in the compositor and then directly ticked
the scheduler-owned controller there. The tree also directly ticked
scheduled controllers before build, duplicating their scheduled
callbacks once they ran. Value callbacks are observable even when
the animation value is unchanged, so repeated identical timestamps
were not harmless.

The tree now propagates mode to scheduler-owned animation wrappers
without stepping their controllers directly. Their scheduler callback
is the only owner of their clock. Manual controllers still use the
retained animation clock, and automatic start/repeat remains available.
The mounted test observes actual callbacks and the same retained
ticker element across the mode change. It passed with 45 nearby native
ticker, navigation, lifecycle, and animation controls.
