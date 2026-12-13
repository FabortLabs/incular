# Focused editors in grouped sliver lanes

The pre-existing native `flutter350_sliver_cross_axis_focus` regression
failed unchanged on published master: a focused editor disappeared when
its fixed-extent lane scrolled outside the cache. This was separate from
the two-dimensional grid.

The cross-axis group was forwarding an older focus-only call that the
fixed-extent child no longer implemented. It now removes its lane scope and
forwards the same source for retention and release to the lane's actual
materializer. Capped and uncapped lanes keep the original editor and
input client while offscreen. The editor cannot be hit while parked.
After blur the cell retires; scrolling back creates a new input client
with the controller's draft intact.

The two authored pinned Flutter checks in
`reference-probes/test/sliver_cross_axis_editor_retention_test.dart`
passed. The existing focused native control now passes both lane forms,
and the two-dimensional focus/keep-alive tests remain green. The authored
cases do not advance the original-case count.
