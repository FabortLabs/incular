# Mounted scroll notification ordering

The eight originals in `widgets/scroll_events_test.dart` pass unchanged
on the pinned Flutter reference. The counterpart is
`crates/incular-runtime/tests/flutter350_scroll_event_lifecycle.rs`.
Both mount a 1,000px child inside an 800×600 viewport and listen for
Start, Update, and End through the scroll widget's ancestor.

- **:45:** A slow diagonal touch reports Start before any movement,
  Update on the 10px movement, and End on release. Waiting a second at
  each step produces no extra activity.
- **:85:** An idle jump to 100px reports Start, Update, End immediately.
  The next layout does not emit a duplicate.
- **:179, :202:** Two diagonal 500px/s flings produce two complete
  Start/End pairs, whether the second interrupts the first or follows
  a minute of idle time. The native input uses Flutter's 51-sample
  gesture and frame cadence.
- **:221:** Flinging outward at the leading edge reports a balanced
  bracket despite staying at zero pixels.

## Driven animations

The original :64, :96, and :155 cases initially failed because Incular
deferred Start to the first frame. The mounted controller now reports
Start synchronously once laid out, with the ticker still starting at
elapsed zero on the first frame. The native traces also verify:

- Going from idle to a drive reports Start, then the first real Update
  at 10px. The last Update lands at 100px, followed by End and completion.
- A jump during the drive reports the old End followed by the jump's
  Start, Update, End. The interrupted request completes on the next
  tick and never moves to its old target again.
- Replacing a live drive without going idle completes the prior request
  and keeps a single Start/End pair. Its replacement starts without a
  first-frame movement, then ends at 100px.

An authored Flutter control in `driven_scroll_frame_boundary_test.dart`
also confirms that jumping to the current pixels before the first frame
reports only the old End and completes without changing pixels. The
native control agrees, and its reduced-motion path lands and closes the
already-announced bracket exactly once. The reentrant hold control
preserves the original End, idle direction, and next Start ordering.

All eight original registrations are paired. The 10 focused lifecycle
checks and 18 neighboring runtime activity, animation, detached-controller
and reentrant-jump checks passed after the change.


## Pointer takeover before the first tick

The authored Flutter controls and mounted native tests agree that a touch
down between animateTo and its first tick ends the pending drive before a
new drag Start. It releases the old request without moving from zero.
When the content itself has a tap handler, the stop tap must not reach
the child. The immediately following tap reaches it exactly once. Before
this follow-up, Incular left the request active or allowed the stop tap
to invoke the child's handler. All three pinned authored controls and
28 focused native checks pass. The authored scenarios do not change the
official registration count.
