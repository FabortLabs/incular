# Asynchronous widget snapshots

All six pinned AsyncSnapshot originals in `widgets/async_test.dart`
passed. The native cases distinguish missing data from a computation
failure, borrow the original error and trace without replacing either,
and preserve the trace through a connection-state change. Nothing and
Waiting are different states, but neither has a value, error or trace.
A failure without a supplied trace has an empty trace and compares
equally when constructed twice from the same error.

Flutter throws on `requireData` failure. The public typed Rust API
reports either failure or missing data in `Result` without losing the
error payload. All 12 focused native async-builder tests passed.
