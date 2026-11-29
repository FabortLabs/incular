# Foundation service extensions: focus and semantics dumps

The pinned Flutter tests verify the callback registered under each service
extension name, not just the existence of diagnostic methods.

| Original line in `foundation/service_extensions_test.dart` | Native observation | Disposition |
| --- | --- | --- |
| 294, focus tree | A mounted runtime without focus widgets reports exactly one root scope, no primary focus, and the same snapshot on repeated reads. | Partial: native typed method, not a VM service response; the synthetic scope has no separately formatted object hash. |
| 363, semantics in traversal order | With platform semantics disabled, a drawn view reports no generated tree and explains how to enable collection. Querying doesn't schedule a frame. Once requested, the next frame supplies actual labels. | Partial: native per-window diagnostics and application handles, not the VM extension and its exact response text. |
| 382, semantics in inverse hit-test order | The inverse query reports the identical missing-tree notice. With real nodes, it lists a pair of overlapping semantic children in the opposite order from traversal. | Partial for the same transport and wording differences. |

The first exact-name run against the untouched file passed the three test
bodies and failed the suite-wide teardown's coverage count (6 versus 31).
The focused reference runner uses a scratch copy and changes only that
assertion, to the number of selected tests plus three bookkeeping entries.
It keeps the assertion for the full number of extensions registered by the
binding, every selected test body, and the rest of setup/teardown. This
rerun passed all three. None of these comparisons adds paired credit.

```sh
bash audits/flutter-3.50.0-parity/run-service-extension-reference-linux.sh \
  'Service extensions - debugDumpFocusTree' \
  'Service extensions - debugDumpSemanticsTreeInTraversalOrder' \
  'Service extensions - debugDumpSemanticsTreeInInverseHitTestOrder'
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_focus_debug_trace --test flutter350_rendering_pipeline \
  --test flutter350_semantic_point_paint_order -- --test-threads=1
```
