
## Typed interpolation contracts

The four pinned generic Tween error registrations (:12, :31, :54,
:80) ran and passed. Flutter accepts a generic value first, then
reports missing arithmetic support or a non-integer result when
interpolation runs. Incular has a different typed entry point.
A compile-fail test demonstrates that an opaque copyable type
without an interpolation policy cannot construct a `TweenValue`.

Color, Rect and integer values do have explicit Incular policies.
Actual native evaluations preserve endpoints, interpolate black to
white channel-wise (26 at 0.1), move both rectangle edges to 0.2
and 9.4 at 0.1, and round integer midpoints in both directions.
All three value tests and the compile-fail case passed. These are
intentional Rust adaptations: the unsupported type is rejected
earlier, and the supported types implement the specialized behavior
rather than emitting Dart runtime diagnostics. The four cases are paired
comparisons with a deliberate contract difference, not compatibility passes.
