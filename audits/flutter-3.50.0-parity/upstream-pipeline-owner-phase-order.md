# Rendering: PipelineOwner phase order

All five selected pinned registrations passed unchanged. The mounted
native order test and three existing runtime pipeline checks passed.

Flutter makes ordering guarantees across explicit parent/child pipeline
owners. Incular isolates native window roots and orders retained render
nodes *within* each root. The comparisons are partial, not claims that
the public Flutter owner or its callback precedence exists verbatim.

| Original line | Verified native behavior |
| --- | --- |
| 17 | Only the dependent window requests a frame when its real layout delegate is invalidated, and duplicate invalidations coalesce into one host wake. No Flutter owner callback-versus-manifold routing. |
| 67 | Actual custom layout delegates run parent first, then child. Neither paints during layout. |
| 123 | The retained compositor contains the child's real nonempty 128/255 opacity group before the scene is painted. No matching dirty-read assertion for a mutable `needsCompositing` getter. |
| 146 | The mounted custom paint callbacks occur in parent-then-child order, and the emitted red source rectangle precedes the child's blue source rectangle. |
| 215 | Explicit semantic parent and child labels are published in the retained hierarchical graph, independently of painter callbacks. The native test does not imply the same cross-owner semantics callback sequence. |

```sh
r=audits/flutter-3.50.0-parity/run-reference-linux.sh
bash "$r" upstream rendering/pipeline_owner_tree_test.dart \
  'onNeedVisualUpdate takes precedence over manifold' \
  "parent's render objects are laid out before child's render objects" \
  'updates compositing bits on children' \
  "parent's render objects are painted before child's render objects" \
  "parent's render objects do semantics before child's render objects"
cargo test --locked --offline -j1 -p incular-widgets \
  --test flutter350_render_pipeline_order -- --test-threads=1
cargo test --locked --offline -j1 -p incular-runtime --features devtools,hot-reload \
  --test flutter350_rendering_pipeline -- --test-threads=1
```
