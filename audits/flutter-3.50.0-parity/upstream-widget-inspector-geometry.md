# Widget Inspector geometry

## Collapsed and zero-area inspector targets

The unmodified pinned `widgets/widget_inspector_test.dart:286,587` passed.
Flutter mounts its inspector in a zero-area view and survives a tap on a
collapsed transform. The native counterparts drive the real desktop
`DevToolsState` against mounted retained windows. They check that a
zero-area view has no hit or inspector paint and that a collapsed affine
transform does not expose its three text children to selection. No
design system or networked DevTools client is needed.

## Removing stale hover paint

On a visible target, Select Widget adds its normal outline and label.
Before the fix, moving to a point with no target retained both commands.
Moving outside the native window could also leave the last hover drawn.
The picker now clears its hover on an empty hit, on native cursor leave,
and when a new inspection starts. It retains the intentional
window-selection frame and does not release mouse capture early.
The regression compared actual overlay paint commands and reproduced the
stale outline before the fix. The desktop inspector target passed all
12 focused tests after the fix.

These cases do not claim parity for Flutter's ordered list of all
overlapping inspector candidates or its inspector-specific goldens.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/widget_inspector_test.dart \
  'WidgetInspector does not crash at zero area' \
  'WidgetInspector non-invertible transform regression test'
cargo test --locked -j1 -p incular-desktop --features devtools \
  --test devtools_inspect -- --test-threads=1
```
