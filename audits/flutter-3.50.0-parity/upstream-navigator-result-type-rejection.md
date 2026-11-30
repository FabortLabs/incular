# Invalid route-result types

Unchanged Flutter `navigator_test.dart:6515` and `:6579` passed. A
real tap opens a bool-typed page, then another submits a string through
the direct or guarded pop path. Both native probes reject the string
and return the original value to the caller while keeping the same
page mounted. The bool future stays pending; an eventual bool closes
that same route and completes the original future.

Flutter reports a FlutterError with the provided and expected type
names and route diagnostic. The first native pass verified stack and
result lifetime; the structured failure paths below close the
diagnostic gap.

## Structured direct and guarded failures

The native `try_pop_with_result` and `try_maybe_pop_with_result`
paths now return a structured `FlutterError` along with the original
value. The compatibility methods that return only the original value
continue to work. Tests open and submit the wrong String via real taps
on each route, then compare the operation-specific summary, explanation,
anonymous PageRouteBuilder settings, live controller at rest with value
1.000, and original result. The caller sees the diagnostic directly
rather than a log. The same route element and pending bool completion
survive both rejection paths and still finish on a subsequent valid pop.
The meaningful controller state is compared without a Dart object hash.

An additional check verifies that a mismatch never invokes a pop guard,
consumes a local-history entry, or completes the typed caller. A valid
value can still be blocked or handled locally without a type error.
Both unchanged Flutter registrations and 26 focused Incular checks
across rejection, result lifetime, and PopScope passed.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream \
  widgets/navigator_test.dart \
  'Navigator.pop throws FlutterError when popped with mismatched type' \
  'Navigator.maybePop throws FlutterError when popped with mismatched type'
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_navigator_result_type_mismatch \
  --test flutter350_pop_scope_typed_result --test flutter350_navigator_route_result \
  -- --test-threads=1
```
