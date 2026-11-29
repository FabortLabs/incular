# LookupBoundary and retained inherited values

Reference: Flutter 3.50.0 (`ab2912035e160d9cad6306df307576da6128ebdb`),
`widgets/lookup_boundary_test.dart`. The exact eight registrations below
passed unchanged.

| Registrations | Retained Incular check |
| --- | --- |
| :14, :42, :66 | Normal inherited lookup goes through the boundary. An explicitly bounded dependent cannot reach a provider above it, can see a provider inside, and chooses the nearest inside provider over the same type outside. |
| :97 | A bounded dependency with an available scope sees value 1 then value 2 in two actual builder invocations. |
| :245, :275, :301 | Non-listening lookup compares actual retained scope identity, not just equal values. The ordinary lookup identifies the provider above the fence; the bounded lookup cannot see it. Below the fence, the two lookups identify the same inner scope, distinct from any outer provider. |
| :334 | A non-listening lookup does not cause a second builder invocation when its provider changes. |

Incular previously erased the entire inherited environment at a
LookupBoundary. It now limits opt-in queries and preserves ordinary
inheritance, including Directionality in directional painting. The old
hard isolation is still available as `Widget::environment_boundary`.
A dependent lookup subscribes to the boundary and to the visible provider,
not to a hidden provider outside it. A change above the fence does not
wake a consumer that requested only the bounded value.

The unchanged `widgets/view_test.dart:58` also pairs. A mounted child
cannot read its ancestor View through LookupBoundary and View::of reports
that the View exists but is hidden by the boundary, distinct from a missing
View. Overlay::maybe_of likewise sees an inside host but no host above the
fence. All 25 focused inheritance, decoration and View tests and the
focused mounted Overlay test passed.

Native replay:
```bash
cargo test --locked -j 1 -p incular-widgets --test flutter350_lookup_boundary \
  --test flutter350_container_decoration --test inherited_context_contracts \
  --test view_lookup -- --test-threads=1
cargo test --locked -j 1 -p incular-runtime --test flutter350_overlay_batch_insertion \
  lookup_boundary_hides_the_outer_overlay_but_not_a_nearer_host -- --test-threads=1
```
