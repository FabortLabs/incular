# PlatformRouteInformationProvider: history and ownership
Pinned Flutter: `packages/flutter/test/widgets/router_test.dart` and the
provider in `packages/flutter/lib/src/widgets/router.dart` at
`ab2912035e160d9cad6306df307576da6128ebdb`.

| Flutter registration | Compared behavior |
| --- | --- |
| 924, updates route information | The actual JSON method-channel requests are ordered `selectMultiEntryHistory`, then `routeInformationUpdated`. Changed URI pushes, state-only updates replace, neglect always replaces, and navigate always pushes. Exact URI, state, and replace payloads are asserted. |
| 988, semantically equivalent query parameters | An unescaped slash vs percent-encoded slash, query-key reorder, and values reordered under the same key all replace, while the provider stores and reports the incoming URI spelling unchanged. A duplicate-count change and a fragment change separately verify that the comparator does not ignore meaningful changes. |
| 1721, allocation events | The provider emits one debug creation and one disposal with the same allocation identity. Incular disposes on final shared-handle retirement rather than an explicit Dart call. |

The native harness also checks that the route message is sent without
waiting for the history-mode acknowledgment. Inbound platform routes update
the engine baseline without echoing an outbound report and are claimed by
the explicit application bridge only while the provider has subscribers.

Verification: three unmodified original Flutter tests and 38 focused
Incular history, URI, inbound-route, and activation tests passed.
