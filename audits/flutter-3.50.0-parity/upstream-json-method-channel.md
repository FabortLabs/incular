# JSON method channel

Pinned Flutter 3.50.0 `services/platform_channel_test.dart`.

## Outbound method calls

The exact registrations :49, :86, :124, :139, :165, and :182 passed.
Native tests compare the sent JSON method name and arguments on the
named channel. Success keeps the returned string. Null list and map
results do not become empty collections. A platform error preserves its
code, message and mixed integer/decimal details. A missing mandatory reply
uses the method and channel in its missing-plugin error; an optional
channel returns null. A success envelope carrying null is not mistaken
for a missing plugin.

The exact :65 and :101 nonempty collection registrations now have
comparisons for both call paths. Both frameworks return the original
string elements through their list and map helpers. Flutter's direct
generic List/Map cast fails; Incular deliberately decodes explicitly
requested Rust types through `invoke_typed`, so it succeeds with the same
encoded reply. Raw `invoke` instead returns the untouched JSON value.
Bad element types fail the typed decode without failing the raw call.
These two direct-cast differences are paired mismatches, not missing
wire coverage. Both original null collection controls and 11 focused
native channel checks passed.

## Inbound handler replies

The exact :221, :237, :251, and :274 registrations passed. The native
receiver decodes the actual method bytes and accepts a one-shot,
asynchronously deferred envelope. An unimplemented method replies with
no bytes, success uses the one-value envelope, a specific platform error
retains its code and message, and a different typed application error
maps to code `error` with its display text. This adapts Dart exceptions to
Rust results, without catching Rust panics or replacing error types with
string matching.

Seven focused native channel tests and twenty nearby receiver, menu, and
optional-channel regression tests passed. The standard binary method
codec is unchanged. No credit is claimed for test messenger mock-handler
identity or for EventChannel subscription and cancellation.

## Basic request/reply messages

The exact pinned :14 and :24 `BasicMessageChannel` registrations passed.
The native sender puts unwrapped UTF-8 `hello` on channel `ch` and decodes
`hello world` from its reply. The receiver decodes those raw input bytes
and issues the same unwrapped UTF-8 reply in a later microtask, exactly
once. No method name or envelope is introduced.

Native controls also distinguish no bytes from an empty byte buffer
in both directions, reject invalid UTF-8, and round-trip nested JSON and
standard binary values through the same channel interface. The transport
hands the codec a nullable payload unchanged; older method callers wrap
their encoded request in `Some`. Three new native channel tests and 36
nearby platform tests passed; the browser platform crate was checked for
Wasm and the mounted editor integration was re-run.

## JSON event broadcasts

Both original EventChannel registrations pair. The inbound handler is
installed before the first `listen` call, retains the supplied
arguments for `cancel`, and delivers the two data events in order.
A null binary message ends the stream and triggers a single cancellation.
A success envelope containing a null value remains a data event instead.

A platform error retains its code, message and details as a stream error
event without ending the stream. Start/stop failures go to the operation
reporter rather than the subscribers. Additional controls check multiple
subscribers, removal before delivery, no replay for late subscribers,
and one terminal event for a subscriber after close. All four focused
event-channel tests and seven existing JSON method-channel tests passed.
The JSON-specific adapter matches the codec used by these originals;
the standard-codec event adapter and unrelated mock APIs are not claimed.

## Direct missing-plugin inbound dispatch

Both pinned registrations at :191 and :206 passed. Direct host dispatch
consults the handler registered at dispatch time. It replies with no bytes
exactly once if none is present, whether the handler is cleared before
the request or after the reply. This is distinct from engine delivery,
which retains early packets in the channel buffer. A separate native
control installs a handler before the missing reply is delivered, verifies
the old request does not replay and confirms a fresh request reaches the
new handler. All 23 focused native channel tests passed.
