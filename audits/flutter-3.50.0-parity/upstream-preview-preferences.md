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
network connection or the preview client's startup. At that stage the native live transport had not been exercised. The
running-host comparison below closes that evidence gap for :122.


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
adjacent execution tests, and two preference RPC tests passed. Those
checks did not exercise a connected native preview client or an embedded
inspector. The running-host comparison below pairs :78; :100 remains
partial.

## Settings through a running preview process

The unchanged pinned `:122` registration passed again. The native
comparison starts the actual compiled WebGPU preview host in server-only
machine mode and communicates with it over the process-owned stdin/stdout
pipes. The opt-in `--preference-file` path is separate from the generated
scaffold; no browser HTTP route exposes the setting.

The real child process creates an empty file. It writes `myKey: foo`, reads
it back, replaces it with `bar`, writes and reads boolean `flag: true`, and
removes `myKey`. The test checks the actual JSON on disk after each
mutation, reopens the surviving flag from a new store, and confirms the
original HTTP URL still serves the same compiled WASM without a restart.
Malformed and oversized frames each produce their own error; the next
valid request still reads the flag. Omitted values and unknown methods
are distinguished from valid explicit removal.

The same live preference session also survives removal of the generated
scaffold, an intentionally failed rebuild, and a successful rebuild over
the same stdin pipe and serving URL. Both focused machine settings cases,
the legacy stdin restart case, and four adjacent preference cases passed.

This pairs :122 with a transport difference, not DTD compatibility.
Flutter's Dart client translates a missing preference into null; the
native machine client receives the underlying missing-key code 200.
The native host does not claim a Flutter DTD or embedded inspector.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh scaffold-cli dtd_services_test.dart \
  'WidgetPreviewDtdServices can set and retreive values from PersistentPreferences'
cargo test --locked --offline -j1 -p incular-devtools --features preview-discovery \
  --test flutter350_preview_compiled_host -- \
  web_server_machine_preferences_round_trip_through_the_running_host --exact --ignored --test-threads=1
```

## Correlated requests reach the live restart handler

The unchanged pinned `:78` fixture passed again. Its DTD client receives
a successful response and the registered restart callback fires. The
native counterpart starts the real WebGPU preview command and sends
`hotRestartPreviewer` with a request ID over the same inherited machine
pipe used for settings. It first rejects an invalid parameter without
publishing a new generation. Valid requests receive a correlated success
before the host starts the rebuild. The test observes both a real failure
and then a real successful rebuild: failure retains the prior WASM
bundle; success publishes new WASM at the unchanged entry URL. Legacy
plain-text restart and live settings requests continue to share the pipe.
The two live preference checks and the legacy restart regression passed
again with the correlated request path enabled.

This pairs :78 with a transport difference. Flutter uses DTD and observes
a host callback; the native process uses its owned pipe and verifies the
actual queued rebuild. This does not pair the inspector address case
(:100), whose embedded tool-server startup is still not implemented.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh scaffold-cli dtd_services_test.dart \
  'WidgetPreviewDtdServices handles hotRestartPreviewer invocations'
cargo test --locked --offline -j1 -p incular-devtools --features preview-discovery \
  --test flutter350_preview_compiled_host -- \
  web_server_machine_control_accepts_and_executes_a_hot_restart --exact --ignored --test-threads=1
```
