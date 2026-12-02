# Snapshot restoration across moving child scopes

The two unchanged registrations in pinned Flutter 3.50.0
`widgets/restoration_scopes_moving_test.dart` passed.

- **Line 9, widget moves scopes during restore:** the mounted Incular
  counterpart drives real taps and replaces the persisted snapshot.
  It reproduces the visible counter sequence 0 → 1 → 2 → 1 → 2 → 1 → 6 → 6
  → 7 → 7 without replacing the mounted counter. Before the fix, restoring
  the snapshot that disabled the child scope incorrectly loaded the old 1
  before detaching. The regression checks every requested frame during
  that transition, not just the settled result. An additional control puts
  an unrelated restorable property between the ancestor and child.
- **Line 91, restoration is turned on later:** both show the original
  mounted child and acquire a scope after restoration is enabled.
  Incular uses a retained ambient dependency, not Dart's subclass
  `restoreState(oldBucket, initialRestore)` and `didToggleBucket` hooks.
  The initial/old-bucket callback trace is therefore not equivalent.

Incular still applies rebinding outside the pure build phase. It now
rejects stale child candidates if an ancestor's restoration changes the
live scope or is still pending. An unrelated branch is not put on hold.
Flutter's Dart mixin callback trace is not inferred from the native fixture.

Focused verification: 3 native scope-move cases, 21 restoration mixin
cases and 35 navigator restoration cases passed. The stricter requested-frame
scope-move tests also passed independently.
