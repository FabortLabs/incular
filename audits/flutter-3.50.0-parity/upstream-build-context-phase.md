# BuildContext debug build-phase flag

All three pinned BuildContext.debugDoingbuild registrations at
`widgets/framework_test.dart:1508,1523,1592` passed. A native stateless
builder reports true only while its actual callback runs. External
inspection of the same retained element returns false.

The native stateful test records dependency-effect false and actual
builder true on first layout and after replacing an inherited value,
without remounting the stateful child. This is partial, because
Incular's mounted state API does not expose Dart's separate subclass
hooks for initialization, widget update, deactivation and disposal.

The RenderObjectWidget callback case ran upstream. Incular still uses
a separate rendering context and does not offer a matching public
RenderObjectWidget creation/update callback for this flag. Sixteen
focused native build, inherited-context and lifecycle checks passed.
