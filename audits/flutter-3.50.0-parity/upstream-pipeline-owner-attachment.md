# Rendering: PipelineOwner attachment and mutation guards

All fourteen selected pinned registrations passed unchanged. Eight
native adoption tests, six native multi-view checks and a targeted
compile-fail doctest passed.

| Original line | Native result |
| --- | --- |
| 97, 183 | Compared. Flutter rejects direct upstream render invalidation during a child owner phase. Native callbacks cannot mutate another owner, but may queue a typed application-state change for another view. The [two-view focused test](upstream-pipeline-owner-phase-order.md#verified-work-guard-and-owner-model-differences) confirms the second view does not synchronously rebuild the first. |
| 257 | Compared guard difference. Both reject a direct write from a child callback when the owning phase is guarded. Incular materializes custom-painter semantic regions before paint, and exposes no mutable rendering-owner hierarchy. |
| 556, 590, 597 | Partial. Native adoption consumes the actual Runtime by value; the compile-fail case proves the same value cannot be attached to a second Application. Extraction permits a later intentional transfer, with the same mounted root. Flutter keeps explicit parent relationships and throws runtime assertions. |
| 573 | Paired. A fully laid out native Runtime with no work and the same host metrics can be adopted without requesting a frame. Driving an idle tick and extracting the Runtime preserves root and render IDs, with no mounting or unmounting. |
| 584, 635, 641 | Partial mismatch. Closing an unknown or retired local window ID returns false rather than asserting. The native controls prove that a retired generation cannot close a new live window occupying its slot and that an ID from an independent application cannot resize or close a window. There is no Dart-style nested-owner drop API. |
| 705 | Compared. A real LayoutBuilder can reorganize the application's own subtree during layout, retaining an existing global-keyed element and render node. No arbitrary owned PipelineOwner list is exposed. |
| 734 | Reference only. No imperative cross-owner child-list callback in the native API. |
| 790 | Partial. `Application::active_window_ids` inventories each actual live root once, removes a closed root, and reflects the fresh generation after slot reuse. The inventory is flat, not a visit of an arbitrary owner subtree. |
| 815 | Compared. Native diagnostics report the mounted root under each live window on actual lines. Their structure and formatting are not Flutter's nested-owner dump. |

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


## Mounted layout visits and diagnostic output

The unchanged pinned :17, :215, :705, :734 and :815 all passed. The
runtime pipeline and diagnostic targets and widget global-key and
order targets passed 17 native tests. The following four registrations
are compared interface differences:

- **:17:** Native layout invalidation wakes the affected view once.
  Repeated invalidations coalesce, another view stays idle, and the
  actual next paint has the updated geometry. The callback is part of
  the native view scheduler, not Flutter's explicit owner callback
  taking precedence over a manifold.
- **:215:** The mounted semantic parent precedes the published child
  in traversal and owns it in the graph; collecting semantics does not
  run a paint callback. This native tree ordering is not Flutter's
  cross-owner semantics callback sequence.
- **:705:** A real retained node crosses a LayoutBuilder boundary in
  either direction and ends up under the expected parent with the
  original element, render object and 10 × 10 bounds. Flutter mutates
  a list of PipelineOwners; Incular reconciles the layout-owned subtree.
- **:815:** A native dump originally joined the whole application with
  literal backslash-n escapes. It now prints the two live windows and
  their nested root summaries on separate lines. A second read returns
  the same output without scheduling work. Closing a view removes just
  its own lines.

The Flutter :734 cross-owner child-list assertion is still reference
only; state invalidation across independently driven views does not
by itself establish that mutable hierarchy contract.

```sh
r=audits/flutter-3.50.0-parity/run-reference-linux.sh
bash "$r" upstream rendering/pipeline_owner_tree_test.dart \
  'onNeedVisualUpdate takes precedence over manifold' \
  "parent's render objects do semantics before child's render objects" \
  'can adopt/drop children during own layout' \
  'cannot adopt/drop children during child layout' 'printing pipeline owner tree smoke test'
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_pipeline_owner_dump --test flutter350_pipeline_owner_phase_writes \
  --test flutter350_rendering_pipeline -- --test-threads=1
cargo test --locked --offline -j1 -p incular-widgets \
  --test global_keys --test flutter350_render_pipeline_order -- --test-threads=1
```

## Cross-owner semantics writes

The unchanged :257 original passed. Its assertion is that the child
description callback ran; the original can run that callback as part
of marking semantics dirty, before publication. An
[authored pinned control](reference-probes/test/child_semantics_owner_reference_test.dart)
instead attempts the write inside the child's actual semantics
publication callback. Flutter asserts before changing the parent;
an ordinary update after the flush still reaches the parent.

On Incular, two mounted windows use separate retained semantic graphs
and mobile accessibility projections. The second window's real
custom-painter region builder attempts to change the first window's
label. The pure callback rejects the write before mutating the signal
or waking the first window, while the child still publishes its own
region. The normal between-frame write then updates the first
window's existing native-facing node ID once, with no new child
publication. The native callback runs before paint as a layout
builder, not during a nested rendering-owner flush. This is a paired
phase/interface difference, not a claim that both implement the same
owner API. Both Flutter cases and 15 focused native checks passed.

A second native control uses the runtime's actual semantics update
handler rather than its painter layout callback. The publication
handler may set application state shared with an independent
window. That write requests a later parent frame, but does not
reenter its build or send an accessibility update in the child's
frame. The next parent frame publishes the new label with the same
native-facing ID, and the child publishes no duplicate. This differs
from trying to dirty Flutter's mutable parent render owner directly.
All 16 focused native tests passed in this follow-up.
