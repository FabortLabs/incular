# RawGestureDetector diagnostic and replacement boundaries

All four remaining pinned registrations in
`widgets/gesture_detector_test.dart` passed. They inspect Flutter's
state diagnostics or invoke its imperative replacement method.

| Line | Native evidence and remaining difference |
| --- | --- |
| 1086 | Paired. The mounted native detector prints only `gestures: <none>` with no fabricated behavior override. |
| 1100 | Paired mismatch. Mounted tap and long press instances are listed in factory order with an explicit `deferToChild`. Removing the tap factory updates the same detector's live diagnostic list. The displayed native delegate is named `SemanticsGestureDelegate()` rather than Flutter's private test class. |
| 1140 | Paired. Flipping exclude-from-semantics on the mounted detector removes the override from the info-level properties and adds `excludeFromSemantics: true`. Separate controls confirm this does not replace the pointer recognizer. |
| 1210 | Flutter rejects calling its imperative replacement method outside layout. Incular exposes recognizer factories through descriptors. A native `LayoutBuilder` replacement updates actions on the same node, but is not an invocation of Flutter's imperative phase-guarded API. |

All three exact diagnostics originals and 18 focused native checks
passed. The derived properties read existing recognizer instances and
do not enter the pointer arena. The imperative replacement case :1210
remains reference-only.

```sh
cargo test --locked -j1 -p incular-runtime --test flutter350_raw_gesture_semantics --test flutter350_mounted_gesture_detectors -- --test-threads=1
```

## Removing a recognizer during an in-flight touch

Three authored pinned Flutter tests rebuild the same RawGestureDetector while
a pointer is down. Removing horizontal drag before acceptance leaves the
pending tap intact, which fires once on release. After horizontal drag
wins, removing the losing tap does not finish the drag; the next real
pointer samples deliver one update and one end. Removing the winning drag
leaves the previously rejected tap silent.

Incular previously cancelled the entire pointer arena route when any
factory type disappeared. Both corresponding mounted Rust checks failed:
there was no tap and no drag update or end. The retained detector now
retires just the removed member. Rejected candidates do not come back
when a winner is removed, and remaining recognizers keep the original
pointer stream. This does not add Flutter's imperative phase-checked
replacement API. The authored tests add no original registration credit.

## Live accessibility action filtering

The authored pinned `raw_gesture_action_filter_test.dart` exercised
`RawGestureDetectorState.replaceSemanticsActions` while a real pointer
was down. The same labeled node retained only its right-scroll action;
attempting either removed action did nothing, the retained action
reported exactly +80 pixels for a 100-pixel detector, and the pending
physical tap still completed exactly once. An empty set removed the
remaining action without hiding the label; restoring tap worked again.

Incular's retained `RawGestureDetector::semantics_actions` passed the
same checks for both built-in recognizers and an explicit semantic
delegate. Updating only the filter does not reinitialize the pointer
factories. This is a descriptor-based action filter, not Flutter's
imperative layout-only recognizer replacement API. The pinned probe and
23 focused native cases passed; there is no new original registration
credit.

### Restoring a temporarily unpublished action node

In the pinned authored probe, filtering every gesture action publishes
the passive text label under a different node ID. The old action ID
cannot invoke a scroll callback while hidden. When tap becomes available
again, the labeled action node returns with its original ID.

Incular used to recreate the action node with a new generation. It now
reserves that identity only while the same detector remains mounted.
The passive label cannot use the reserved ID, and unmounting discards
the reservation. The native test also covers an ordinary descriptor
update and rejects stale actions after a real remount. This verifies
framework node identity and dispatch, not physical screen-reader focus
or additional original registrations.
