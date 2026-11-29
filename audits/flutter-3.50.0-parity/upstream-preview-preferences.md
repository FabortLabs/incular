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

The original scaffold DTD registration at :122 is partial. The
isolated scaffold runner rejects CLI-internal imports, and a direct
Dart VM attempt with the tooling packages could not load the
scaffold's Flutter foundation dependency. The authored fixture
verifies Flutter's real storage class and the native tests verify the
local store, not a live service invocation or UI connection.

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
still partial: the actual Flutter client and the native live transport were
not exercised by these probes. The paired count is unchanged.
