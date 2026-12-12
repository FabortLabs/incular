# Navigator user-gesture observers

Unchanged Flutter `navigator_test.dart:2285` passed. A mounted tap
pushes /A, the animation settles, and starting a navigation gesture
reports the actual /A route and the previous / route to its observer.
Native now exposes that lifecycle instead of only an internal
predictive gesture boolean.

Mounted and direct controls also verify nested starts emit just one
start, final stop emits once, disposing a subscription stops delivery,
and a route handling local history omits its predecessor. Predictive
Start, Commit and Cancel drive the same lifecycle; cleanup still runs
if an application callback panics. Two direct native cases and eleven
nearby predictive Back and scoped navigation cases passed.
