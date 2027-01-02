# incular-devtools-protocol

## Architecture and support

| Contract | Status |
| --- | --- |
| Ownership | Versioned diagnostics messages shared with tooling. |
| API class | backend; re-exports and path overrides follow the [architecture contract](https://github.com/FabortLabs/incular/blob/master/system-design/ARCHITECTURE.md). |
| Support | Opt-in tooling protocol; no runtime dependency. |

Typed, versioned wire protocol between a running Incular application (the
*target*) and Incular DevTools. Depends only on `serde` so the standalone
DevTools UI, the in-target agent, and offline tooling can share it without
pulling in the framework runtime or renderer. Native tools can opt into
`local-discovery` for atomic per-user session leases; this does not add any
filesystem dependency to ordinary protocol or WebAssembly builds. The browser
relay envelope preserves the original versioned JSON text frames.

Diagnostic constraints encode an unbounded maximum as JSON `null` and decode
it back to positive infinity. Finite bounds keep their numeric representation.
This also supports existing targets, whose default float serialization already
emitted `null` for unbounded maxima.

Protocol 5 adds `GetParentChain` and `GetChildren`. Both requests require a
live window and a widget ID from that window. They return compact summaries
of retained elements without subscribing to whole-tree deltas. The path
preserves actual ancestry, while the child query respects debug visibility
scopes. Existing requests are unchanged for earlier clients.

Protocol 6 adds `CallServiceExtension`, which calls one of Flutter's named
service extensions (`ext.flutter.debugPaint`, `ext.flutter.inspector.*`) with
string parameters. The reply and every `ServiceEvent` carry a JSON object as
text, so this crate still needs no JSON library.
