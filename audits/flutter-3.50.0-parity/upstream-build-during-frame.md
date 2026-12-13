# Build requests during a frame

Pinned widgets/framework_test.dart:1393 passed. Its Flutter binding
rejects a build requested during the frame and reports a diagnostic
with a post-frame or layout-builder hint.

The native check mounts a real LayoutBuilder that tries to write a
signal read by its sibling. The pure-build guard rejects the write
before changing the value. The same mutation scheduled explicitly
post-frame succeeds, leaving the first frame at 10 by 10 and updating
the same mounted element to 20 by 20 in the next frame. There is no
unplanned intermediate size. Native reports a pure-evaluation error
rather than Flutter's binding diagnostic, so this is a paired difference.

Application-root builder writes remain a separately audited permissive
contract. Writes made from a different view's layout or paint phase
also still wake the subscribed view without reentering it. All four
selected native tests passed.
