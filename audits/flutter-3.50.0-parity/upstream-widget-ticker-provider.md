# Widget ticker scheduling and lifetime

All 11 pinned registrations in `widgets/ticker_provider_test.dart`
ran unchanged on the Flutter Linux tester. Incular uses native
controller ownership and retained `TickerMode` scopes, not Dart
provider mixins. These comparisons distinguish actual native scheduling
and ownership from diagnostics that are not implemented.

| Original | Evidence |
| --- | --- |
| :12 TickerMode | Exact pending transient callback counts 0 → 1 → 0 for the same mounted repeating controller. Disabled mode also stops changing the value and stops requesting frames. Formatting the descriptor succeeds. |
| :29 navigation | A real animated route produces two transient callbacks during both transitions, zero after it covers the old route, and one after it is popped. The old ticker stops producing values while covered and resumes when uncovered. Flutter reports 2 immediately after push and 1 immediately after pop; native reports 1 and 0 until the outlet presents the next frame. This is a measured timing difference. |
| :51, :249, :258 unused/late lifetime | A mounted unused Rust owner drops without scheduling. Single and multiple native controllers created for the first time during retained owner disposal can be disposed immediately without registering a transient callback. There is no independently mounted provider-mixin object to compare. |
| :63, :102, :145, :188 provider assertion diagnostics | The named mixin cardinality checks and structured invalid-disposal errors remain open. A native control verifies that dropping an otherwise unreferenced subtree with one or two real active controllers cancels its scheduled callbacks through ownership; it does not assert an error for a retained controller outliving a widget. |
| :233, :240 state stringification callback | Dart's overridable provider owner `State.toString` probes have no direct native fixture. No assertion of exact behavior or owner formatting diagnostics. |

Fourteen focused native scheduler and widget tests passed.

```sh
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_widget_ticker_provider --test flutter350_ticker_regressions \
  --test flutter350_visibility_ticker_mode -- --test-threads=1
```
