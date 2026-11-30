# Rendering: PipelineOwner tree and semantics lifetimes

The seven pinned semantics-lifetime registrations passed unchanged.
Six native multi-view checks and eleven semantics activation checks passed.

Incular has an application-level demand scope and separately owned window
render roots, not Flutter's arbitrary nestable `PipelineOwner` and
`PipelineManifold` types. These tests compare equivalent lifetime
behavior at the real window and host-projection boundary, but do not
pretend that creating or closing a window is Dart owner adoption.

| Original line | Verified native behavior and remaining difference |
| --- | --- |
| 295 | Global accessibility demand enables real semantics in every live window and emits each view's own label; dropping the last global handle clears the unleased views. These are sibling window roots, not nested owners. |
| 350 | If one view already owns a local tree, global demand wakes only the other view. The first view publishes no duplicate initial graph, dropping its local handle remains a no-op while global demand is active, and both release at the final global drop. Native window scoping stands in for the manifold. |
| 416 | Releasing one lease leaves semantics enabled while other demand still holds. The native combination uses scopes and host demand, not a child owner handle under a polymorphic manifold. |
| 482 | A local lease retains a live window's semantics when the application-wide lease ends. The held window stays idle and other views release their trees. The final local release retires it. |
| 564 | Initial application binding can see true preexisting demand synchronously and the first frame publishes the appropriate label. This is binding an independently owned runtime, not attaching a detached Dart PipelineOwner. |
| 605 | Windows opened later inherit the active global demand, and their own first projection carries only their own data. Native windows are flat peers with no adoption edge. |
| 649 | A retired window's ID is stale and its reused slot gets a fresh generation. A local handle can outlive a global setting for a live window. Incular does not preserve a closed window's graph for reattachment to another owner. |

These are partial matches with no paired credit.

```sh
r=audits/flutter-3.50.0-parity/run-reference-linux.sh
bash "$r" upstream rendering/pipeline_owner_tree_test.dart \
  'when manifold enables semantics all PipelineOwners in tree create SemanticsOwner' \
  'when manifold enables semantics all PipelineOwners in tree that did not have a SemanticsOwner create one' \
  'PipelineOwner can dispose local handle even when manifold forces semantics to on' \
  'can hold on to local handle when manifold turns off semantics' 'attach update semanticsOwner'
bash "$r" upstream rendering/pipeline_owner_tree_test.dart \
  'adopting creates semantics owner if necessary' 'dropping destroys semantics owner if necessary'
cargo test --locked --offline -j1 -p incular-runtime --features devtools,hot-reload \
  --test flutter350_semantics_activation --test flutter350_multi_view_binding -- --test-threads=1
```
