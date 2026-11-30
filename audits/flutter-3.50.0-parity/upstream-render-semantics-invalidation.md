# Rendering objects: scheduling and publishing semantics

All five named registrations from the unchanged pinned
`rendering/object_test.dart` passed. Two focused native runtime tests
passed on a mounted tree.

| Original line | Native comparison | Disposition |
| --- | --- | --- |
| 55 | Marking a live render object via its element requests a future frame. Duplicate marks coalesce, the pending semantics flag clears on the frame, layout counts and child paint counts stay unchanged, and no identical native semantics update is sent. | Paired match |
| 77 | Scheduling a changed semantic label does not publish synchronously. The next frame collects it and supplies one real native projection update. | Partial: host projection is explicitly pulled instead of a Dart `PipelineOwner` callback invoked within `flushSemantics`. |
| 96 | A dormant native graph ignores marks, but an internal lease can collect accessible data without any host callback. | Partial mismatch: Flutter requires an update callback on the owner, while Incular allows internal inspection with no host publisher. |
| 101 | The next native projection emits the changed label on the prior node ID, and repeating projection of the same generation emits nothing. | Partial: the explicit native projection is not `SemanticsOwner.sendSemanticsUpdate` and does not invoke a Dart UI callback. |
| 119 | Removing the mounted semantic subtree retires its render identity and removes its label. Invalidating the old element then produces no work and requests no frame. | Paired match |

Only the two exact scheduling/detachment behavioral cases add paired
credit. Neither the test nor implementation rebuilds an otherwise
unchanged CustomPainter layout descriptor just to change semantics.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream rendering/object_test.dart \
  'ensure frame is scheduled for markNeedsSemanticsUpdate' \
  'onSemanticsUpdate is called during flushSemantics.' \
  'Enabling semantics without configuring onSemanticsUpdate is invalid.' \
  'onSemanticsUpdate during sendSemanticsUpdate.' 'detached RenderObject does not do semantics'
cargo test --locked --offline -j1 -p incular-runtime --features devtools,hot-reload \
  --test flutter350_render_semantics_invalidation -- --test-threads=1
```
