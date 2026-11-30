# Navigator restoration

Flutter's pinned `packages/flutter/test/widgets/navigator_restoration_test.dart`
uses neutral route widgets with tappable per-route counters. The Incular
counterparts mount a real `RouteOutlet` with a native pointer hit target and
check the current route's settings, mounted identity, and visible semantics.
They dispose and recreate both navigation and the widget tree, backed by the
application restoration store. For Flutter's `restoreFrom` step, the
counterpart reopens from a byte-for-byte earlier store checkpoint; it does not
claim support for replacing the engine restoration bucket in a running app.

| Original line and registration | Native test | Comparison |
| --- | --- | --- |
| 13 `Restoration Smoke Test` | `restoration_smoke_restarts_and_rolls_back_the_live_route_counter` | Root counter advances by taps, survives a fresh launch, and reopens at 2 rather than the later 3. |
| 35 `restorablePushNamed` | `restorable_named_push_preserves_covered_route_state_and_argument` | Covered Home stays mounted with count 1 and is absent from visible semantics. Foo is rebuilt with argument 3 and its own count 1. Rolling back removes Bar (argument 4) and reverts Foo from 2 to 1. Popping Foo reveals the original Home count. |
| 142 `restorablePushNamedAndRemoveUntil` | `restorable_named_push_and_remove_until_does_not_resurrect_the_root` | A predicate that always rejects removes the root from the live and restored history. Foo's argument and counter survive; rolling back discards the later Bar entry. |

Incular opts in with a stable application `RestorationScope` and
`NavigatorRestoration::bind`, rather than a Dart widget constructor parameter.
Factories are declared in `RouteRegistry`; the binding now reads and writes the
stack automatically. Counter values are independently bound to restoration,
not smuggled into the route arguments. An Incular-only control verifies saving
route recipe updates and replacing/dropping a binding without continuing to
write to a retired scope; it adds no upstream count.

Evidence:

- Unmodified pinned Flutter: `run-reference-linux.sh upstream widgets/navigator_restoration_test.dart`
  with the exact titles above (five registrations passed in the initial run,
  including two not credited by this comparison).
- Native: `cargo test --locked --offline -j1 -p incular-runtime --test flutter350_navigator_restoration -- --test-threads=1`.
