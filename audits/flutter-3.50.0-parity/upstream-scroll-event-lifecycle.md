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

Five focused native cases pass. The three animation cases are tracked
separately: the initial run found Incular deferred Start to the first
frame, whereas Flutter sends Start before pumping any frame.
