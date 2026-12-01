# RawGestureDetector diagnostic and replacement boundaries

All four remaining pinned registrations in
`widgets/gesture_detector_test.dart` passed. They inspect Flutter's
state diagnostics or invoke its imperative replacement method.

| Line | Native evidence and remaining difference |
| --- | --- |
| 1086 | Flutter's default state prints only the empty gesture list. No corresponding native state-diagnostics dump was compared. |
| 1100 | The native controls switch between installed recognizers and a custom delegate on the same semantic node. The exact Flutter list of debug strings and override type name are not reproduced. |
| 1140 | Native `exclude_from_semantics` withdraws the custom actions without replacing pointer recognition. Flutter's textual diagnostic suppression is not reproduced. |
| 1210 | Flutter rejects calling its imperative replacement method outside layout. Incular exposes recognizer factories through descriptors. A native `LayoutBuilder` replacement updates actions on the same node, but is not an invocation of Flutter's imperative phase-guarded API. |

The eleven native raw-gesture semantic controls and four mounted
recognizer lifecycle controls passed. These cases stay partial or
reference-only; they do not increase the paired count.

```sh
cargo test --locked -j1 -p incular-runtime --test flutter350_raw_gesture_semantics --test flutter350_mounted_gesture_detectors -- --test-threads=1
```
