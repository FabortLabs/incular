# Router restoration at relaunch and during a mounted rollback
Pinned Flutter: `packages/flutter/test/widgets/router_restoration_test.dart`
at `ab2912035e160d9cad6306df307576da6128ebdb`.

| Upstream registration | Compared behavior |
| --- | --- |
| 10, without a RouteInformationProvider | A delegate starts without a route. Directly changing it to `/foo` saves the route without running either route setter. A fresh Router restores `/foo`. After visiting `/bar`, applying the older checkpoint restores `/foo` on the same mounted delegate and element. The restored-path hook sees `/foo` twice and the new-path hook stays empty. |
| 47, with a RouteInformationProvider | With no saved route, `/home` is the initial provider path. A live provider change to `/foo` persists. Relaunch restores `/foo` even though the new provider says `/home`. After the existing provider publishes `/bar`, swapping in the saved scope restores `/foo` on the mounted delegate and view without reading `/bar` as a new path or changing the provider. |

A parser-only direct Router supports delegate-owned configurations without
creating an artificial platform route. `RouterConfig` retains its original
two-way provider/parser requirement. Ambient restoration owns a named child
bucket and applies the saved route when that bucket is rebound; the native
fixture swaps snapshot backends with the mounted Router descriptor intact.
The explicit restoration-scope constructor remains supported.

A separate native regression starts a deferred provider parse before
rollback and completes it afterward. It cannot reach the delegate or
replace the restored `/foo`. Both original Flutter tests and 27 focused
Incular restoration, context, history, and asynchronous-route checks
passed.
