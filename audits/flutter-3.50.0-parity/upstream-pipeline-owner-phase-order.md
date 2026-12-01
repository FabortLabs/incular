# Rendering: PipelineOwner phase order

All five selected pinned registrations passed unchanged. The mounted
native order test and three existing runtime pipeline checks passed.

Flutter makes ordering guarantees across explicit parent/child pipeline
owners. Incular isolates native window roots and orders retained render
nodes *within* each root. The follow-up comparisons record verified differences instead of claiming
a Flutter owner API. The callback precedence and semantics visit results
are in [mounted layout visits and diagnostic output](upstream-pipeline-owner-attachment.md#mounted-layout-visits-and-diagnostic-output).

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


## Verified work guard and owner model differences

All five selected reference registrations passed unchanged in the pinned
Flutter tester. Six native tests passed across the companion targets.

- **:97 and :183:** Flutter deliberately throws when a child pipeline
  marks the parent's render object dirty during layout or paint. Incular
  exposes no mutable parent-owner capability there. A separate native
  window's actual layout or paint callback can set ordinary application
  state. The current paint completes with its original color, the primary
  view does not synchronously build or paint, and only its next proper
  frame paints the new color. A duplicate write neither requests another
  frame nor rebuilds either window. These are measured interface differences,
  not permission to re-enter another view's renderer.
- **:67 and :146:** Native layout and paint call the parent before the
  child in a single retained render tree, and the paint commands preserve
  that order, as observed for Flutter's nested owners. Native top-level
  window frames remain independently driven by the host; there is no
  implicit traversal of separate window owners.
- **:123:** A real mounted child's 128/255 opacity group already has its
  child picture in the compositor before painting. Native ownership is
  expressed by the retained layers instead of Flutter's separately dirty
  and assertion-guarded `needsCompositing` property.

```sh
r=audits/flutter-3.50.0-parity/run-reference-linux.sh
bash "$r" upstream rendering/pipeline_owner_tree_test.dart \
  "child cannot dirty parent's render object during flushLayout" \
  "child paint cannot dirty parent's render object" \
  "parent's render objects are laid out before child's render objects" \
  "parent's render objects are painted before child's render objects" \
  "updates compositing bits on children"
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_pipeline_owner_phase_writes --test flutter350_rendering_pipeline \
  -- --test-threads=1
cargo test --locked --offline -j1 -p incular-widgets \
  --test flutter350_render_pipeline_order -- --test-threads=1
```
