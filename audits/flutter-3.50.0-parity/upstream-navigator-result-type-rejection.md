# Invalid route-result types

Unchanged Flutter `navigator_test.dart:6515` and `:6579` passed. A
real tap opens a bool-typed page, then another submits a string through
the direct or guarded pop path. Both native probes reject the string
and return the original value to the caller while keeping the same
page mounted. The bool future stays pending; an eventual bool closes
that same route and completes the original future.

Flutter reports a FlutterError with the provided and expected type
names and route diagnostic. Incular currently returns the unconsumed
Rust value rather than throwing or furnishing that diagnostic. Both
registrations are partial; the stack and result behavior is verified
but the error representation differs.
