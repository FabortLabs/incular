# Mounted two-dimensional weighted and free pans

The unchanged originals in `widgets/two_dimensional_viewport_test.dart`
passed: six platform variants each for lines 1241 and 1369, plus the
single unparameterized run for line 1432.

| Line | Native result |
| --- | --- |
| 1241 | Weighted-event input starts both equal components before a winner, then locks to the chosen axis for the rest of the contact. Both vertical-first and horizontal-first flows and both diagonal-then-lock sequences match the original positions. Releasing resets the lock. |
| 1369 | Continuous weighting locks vertically, switches to horizontal and returns to both axes during the same touch. Every inspected horizontal and vertical position matches. |
| 1432 | Free input passes both displacement components without weighting. The final horizontal and vertical positions are exactly 115 and 165. |

Before the change, each native test failed at the very first motion:
both mounted offsets stayed zero despite a valid pointer route. Now the
outer vertical position joins the actual gesture arena as a pan and the
horizontal position uses its own live lease and activity. Each position
receives axis-specific drag samples and release velocity. The native
suite also verifies two simultaneous flings, coordinated handoff to a
surviving touch, and cancellation when a programmatic jump supersedes
the horizontal activity. This comparison does not certify every nesting
configuration or platform velocity profile.

Native controls are focused tests for diagonal pans, default locked
drags, wheel arbitration, scroll notifications and activity restoration,
and the gesture multitouch tests. They use one offline Cargo job and
single-threaded binaries.
