# Rendering: PipelineOwner attachment and mutation guards

All fourteen selected pinned registrations passed unchanged. Eight
native adoption tests, six native multi-view checks and a targeted
compile-fail doctest passed.

| Original line | Native result |
| --- | --- |
| 97, 183 | Compared. Flutter rejects direct upstream render invalidation during a child owner phase. Native callbacks cannot mutate another owner, but may queue a typed application-state change for another view. The [two-view focused test](upstream-pipeline-owner-phase-order.md#verified-work-guard-and-owner-model-differences) confirms the second view does not synchronously rebuild the first. |
| 257 | Reference only. Incular has no analogous imperative configuration callback that can dirty a parent owner during the child owner's semantics flush. |
| 556, 590, 597 | Partial. Native adoption consumes the actual Runtime by value; the compile-fail case proves the same value cannot be attached to a second Application. Extraction permits a later intentional transfer, with the same mounted root. Flutter keeps explicit parent relationships and throws runtime assertions. |
| 573 | Paired. A fully laid out native Runtime with no work and the same host metrics can be adopted without requesting a frame. Driving an idle tick and extracting the Runtime preserves root and render IDs, with no mounting or unmounting. |
| 584, 635, 641 | Partial mismatch. Closing an unknown or retired local window ID returns false rather than asserting. The native controls prove that a retired generation cannot close a new live window occupying its slot and that an ID from an independent application cannot resize or close a window. There is no Dart-style nested-owner drop API. |
| 705, 734 | Reference only. No arbitrary nested pipeline-owner child list is exposed during an Incular delegate's layout, so there is no native equivalent of the allowed self-layout mutation or cross-owner assertion. |
| 790 | Partial. `Application::active_window_ids` inventories each actual live root once, removes a closed root, and reflects the fresh generation after slot reuse. The inventory is flat, not a visit of an arbitrary owner subtree. |
| 815 | Reference only. Native application diagnostics describe live windows, not the hierarchy and object-string formatting of Flutter's PipelineOwner. |

Line 573 is the exact behavioral match in this section. Lines 97 and 183 are compared interface mismatches.

```sh
r=audits/flutter-3.50.0-parity/run-reference-linux.sh
bash "$r" upstream rendering/pipeline_owner_tree_test.dart \
  "child cannot dirty parent's render object during flushLayout" \
  "child paint cannot dirty parent's render object" \
  "child cannot mark parent's render object dirty during flushSemantics" \
  'can adopt/drop children during own layout' 'cannot adopt/drop children during child layout'
bash "$r" upstream rendering/pipeline_owner_tree_test.dart \
  'cannot attach when already attached' 'attach does not request visual update if nothing is dirty' \
  'cannot detach when not attached' 'cannot adopt twice' 'cannot adopt child of other parent'
bash "$r" upstream rendering/pipeline_owner_tree_test.dart \
  'cannot drop unattached child' 'cannot drop child attached to other parent' \
  'visitChildren visits all children' 'printing pipeline owner tree smoke test'
cargo test --locked --offline -j1 -p incular-runtime --features devtools,hot-reload \
  --test runtime_adoption --test flutter350_multi_view_binding -- --test-threads=1
cargo test --locked --offline -j1 -p incular-runtime --features devtools,hot-reload \
  --doc 'application::Application::from_runtime' -- --test-threads=1
```


## Verified native ownership and foreign view isolation

Reran the pinned originals at :556, :584, :590, :597, :635, :641
and :790. All seven passed unchanged. The focused native run passed
30 tests plus the scoped adoption compile-fail doctest.

- **:556, :590, :597:** A live native Runtime is transferred by value.
  The compiler rejects a second adoption of the moved value, while a
  deliberate extraction and transfer preserve the same element and
  render IDs. Flutter keeps the objects mutable and uses runtime
  assertions on its owner relationships.
- **:584, :635:** Unknown and retired native IDs return false on close
  instead of throwing a Dart assertion. Closing a live view once,
  repeating on the retired ID, and reusing the same index do not emit
  another close for the new generation.
- **:641:** Two real native applications originally allocated matching
  IDs for their respective windows. Delivering the other application's
  host metrics changed the local target's surface generation from 1
  to 2. Generations now come from a checked process-wide sequence while
  retaining indexed lookup within each application. Foreign metrics,
  foreign close, and retired close all leave the local and remote live
  inventories intact, including after reuse. This guards real native
  application ownership, not the Flutter nested-owner API.
- **:790:** The native live inventory visits each active root once and
  updates correctly on close and reuse. It intentionally reports a flat
  window inventory where Flutter visits immediate children of an
  arbitrary owner in a separate hierarchy.

```sh
r=audits/flutter-3.50.0-parity/run-reference-linux.sh
bash "$r" upstream rendering/pipeline_owner_tree_test.dart \
  'cannot attach when already attached' 'cannot detach when not attached' 'cannot adopt twice' \
  'cannot adopt child of other parent' 'cannot drop unattached child'
bash "$r" upstream rendering/pipeline_owner_tree_test.dart \
  'cannot drop child attached to other parent' 'visitChildren visits all children'
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_multi_view_binding --test runtime_adoption --test flutter350_view_focus_requests \
  --test flutter350_semantics_activation -- --test-threads=1
cargo test --locked --offline -j1 -p incular-runtime \
  --doc application::Application::from_runtime -- --test-threads=1
```
