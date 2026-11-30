# Widget preview preference storage

The authored probe runs Flutter 3.50.0's actual `PersistentPreferences`
with its tooling package configuration. A new store creates an empty
file and reads missing values as null. Inserting a string, replacing
it, storing a boolean, and removing one named value produce the
matching JSON contents. A new store reads the saved flag; malformed
JSON starts an empty snapshot.

Incular's focused native tests verify the same storage sequence plus
typed flag access and a failed file replacement. Native writes stage
the JSON before replacing the previous file; a failed publication
leaves the working snapshot unchanged. Two preference tests and
twelve adjacent preview IDE tests passed.

The first isolated scaffold runner rejected CLI-internal imports, while
the direct Dart VM could not load the scaffold's Flutter foundation
dependency. The authored fixture verifies Flutter's real storage class
and the native tests verify the local store. The exact source now also
runs through the combined runner below.

## Host request and response

`reference-probes/tooling/preview_preferences_rpc_probe.dart` starts the pinned
Dart Tooling Daemon, registers the actual Flutter tool-side widget preview
service, and calls it from a second daemon connection. In addition to the
successful string, boolean, and removal sequence, the probe confirms error
200 for unset keys, -32602 for a non-string key or omitted value, and -32000
when an otherwise persistable integer cannot be read as a supported response.
The Dart probe passed against Flutter 3.50.0 using the CLI package configuration.

The native host handler passed two focused tests for response shape, error
distinctions, and the resulting disk contents; two adjacent storage tests
also passed. The handler accepts host-routed calls but does not itself own a
network connection or the preview client's startup. The original fixture is
still partial on Incular: the native live transport was not exercised.
The paired count is unchanged.


## Exact Flutter scaffold with the real daemon

The combined runner loads the pinned CLI dependencies into an isolated
Flutter engine test process. It runs the unchanged original scaffold
fixture, including the actual Flutter preview client and a real Dart
Tooling Daemon. These three exact registrations passed: :78 exercises
the restart callback, :100 requests the inspector URI before the host
sets it, and :122 writes and reads the native preference file over the
connection.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh scaffold-cli dtd_services_test.dart \
  'WidgetPreviewDtdServices handles hotRestartPreviewer invocations' \
  'WidgetPreviewDtdServices handles getDevToolsUri invocation' \
  'WidgetPreviewDtdServices can set and retreive values from PersistentPreferences'
```

A pinned Flutter tools package configuration and the engine cache are
prerequisites. Neither the CLI checkout nor the scaffold fixture is modified.

## Native restart and inspector address

Native restart requests return success after queueing a real
`PreviewExecution` hot restart. The mounted toolbar uses the same
entry point; both pointer activation and a semantics action reach the
host. The execution gate still holds early requests until the connection
is ready and rejects requests after shutdown.

Inspector requests wait for the host to publish its URL. Both waiting
and subsequent clients receive the same typed response, including the
exact original inspector path, query, and nested WebSocket URI. Cancelling
one request leaves the others active. A host that exits before
publication releases pending requests with an error.

All four new host-control tests, the mounted restart test, three
adjacent execution tests, and two preference RPC tests passed. The
reference registrations at :78 and :100 remain partial in the ledger:
the native tests invoke the host handler, not a connected native preview
client or an embedded inspector. No exact coverage credit was added.
