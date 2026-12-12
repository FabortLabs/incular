# PopScope registration follows the mounted element

The unchanged Flutter `pop_scope_test.dart:366` passed on its six
TargetPlatform variants. The native portable test creates two
mounts of the same cloneable descriptor. Both register a veto; removing
one still vetoes a pop, and removing the last lets Back bubble. The
source descriptor can stay alive without keeping either registration.

Before the fix the two native mounts shared one descriptor-owned
registration. A retained guard whose inherited dispatcher changed
also stayed registered with its original dispatcher. PopScope,
NavigatorPopHandler, and BackButtonListener now bind per mounted element,
drop their tokens at removal, and move an existing binding when its
inherited dispatcher changes. Disabling a BackButtonListener releases
its registration immediately, before the replacement child lays out.

The unchanged :415 nested original ran on Linux; its Android-only
platform-message assertion is not active in that run. In the native
portable fixture an inner root declines Back, the outer root veto
claims it without popping, and changing the veto to allow makes Back
bubble. Four focused native cases and 30 nearby widget controls passed.

Those initial portable tests did not exercise the host's Back decision.
The mounted host comparison is below.

## Connecting the veto to an actual route

An authored Flutter probe confirms that a mounted root veto consumes
system Back while its nested root stays visible, then bubbles when
allowed. On a detail route the same kind of scope reports denial and
then a successful pop. The native baseline missed both cases: mounting
a PopScope without a manually supplied dispatcher did not register it
with the route host.

Animated outlets and named WidgetsApp pages now each give their
current route a retained scoped dispatcher. Normal system Back reaches
that route's guards and passes the actual pop outcome to mounted
callbacks. A hidden guard does not affect the foreground route; the
revealed root can immediately become a veto again. A mounted veto
also prevents predictive motion from starting on that route.
Four direct tests and 34 nearby native controls passed. Programmatic
opaque result delivery and Android's host capability reporting remain
separate checks.

## Mounted route disposition

Pinned :40 and :321 each passed on all six TargetPlatform variants.
The mounted native `ModalRoute::pop_disposition` reports DoNotPop for
the root with a live veto, changes to Bubble as the veto is allowed or
the actual widget is removed, and reports Pop for an eligible secondary
route. The root route remains the same route. The navigator holds only
a weak reference to each mounted guard dispatcher so a queried route
cannot keep a detached widget or its registration alive. Six focused
native cases and 20 nearby controls passed. The original registrations
stay partial because the Android host message is still open.

## Results from programmatic pop attempts

Unchanged Flutter :79 and :107 each passed on all six TargetPlatform
variants. In native, a genuinely opaque Rc object supplied to a vetoed
root pop reaches the mounted PopScope by identity and is returned
unchanged to its caller. A mounted scope can also observe a narrower
integer-typed page: a rejected 13 is reported once, and the eventual
accepted 13 is both reported once and delivered to the original pending
route result. The narrower route remains mounted after the denial.

Incular adds a borrowed Any callback for this path; JSON callbacks
remain available for portable dispatch. The accepted route's lifetime
is marked ended before notification, and a panicking observer cannot
lose the owned result or leave the caller pending. Ordinary system Back
uses the scoped dispatcher's existing notification instead of delivering
the same result twice. Three direct and 30 nearby native tests passed.

## Live secondary toggle and Back ownership

Pinned `pop_scope_test.dart:158` passed on all six TargetPlatform
variants with the unchanged system Back helper. A real native tap
pushes the detail. Both programmatic maybe-pop and the host
pop-route entry point succeed while allowed, fail with the same
detail still onstage while vetoed, and succeed again after a
stateful rebuild allows the pop. The detail's route and probe
element do not remount during the toggles. The six callbacks are
exactly true, true, false, false, true, true.

The host's framework ownership bit stays true any time the
secondary route is onstage, including while it vetoes Back, and
becomes false on the unguarded root. The existing :40 and :321
controls now also check the actual host-facing bit: a vetoed
root owns Back and allowing the same scope, or removing it,
returns ownership to the host while preserving the root route.
The three unchanged registrations ran in all 18 Flutter variant
expansions; 20 mounted native Back and PopScope tests passed.

These pair the boolean consumed by the Android bridge after a
committed frame. They do not claim Flutter's method-channel
transport or physical device animations as a native API.


## Native Back ownership with duplicate or nested guards

The unchanged :366 again passed all six Flutter target variants. The
Incular mounted test uses two keyed positions containing the same
PopScope descriptor, without supplying a dispatcher. Two guards and one
guard both report DoNotPop and keep the actual host-facing Back bit
true; removing the final guard reports Bubble and clears that bit.
System Back follows the same decisions. The root stays mounted and the
second guard's keyed position survives removal of the first.

The unchanged :415 also passed. The authored Android-policy
`nested_pop_scope_host_back_test.dart` additionally reads the boolean
from the real framework method channel using a mock Android host.
A veto between the outer and inner roots gives Flutter ownership.
Allowing the same guard returns ownership to the host without popping
or replacing either route. The retained native test asserts the same
values for the boolean consumed by the Android shell after a committed
frame and verifies actual Back dispatch. All 21 focused native PopScope
and Android ownership checks passed. Both are paired differences for
host transport: Dart method-channel messages versus the native
post-frame ownership query. No physical Android run is claimed.

## A hidden guard is not an unmounted guard

The authored Android-policy `hidden_pop_scope_ownership_test.dart`
compares one guarded root across visible, hidden with maintained state,
and hidden with replacement. Flutter still sends a true host ownership
bit and vetoes Back while the original guard remains mounted offstage.
Removing its element returns Back to the host and the same root bubbles.
Exactly two denied attempts are reported.

The native test retains the same keyed guard child while hiding its
actual painted rectangle. It checks the mounted route disposition,
Android host-facing bit, real Back dispatch, exact callback sequence
and retained-tree invariants. The two runtimes agree at all three
checkpoints. All 10 native mounted PopScope tests passed. This is an
authored test, not a new upstream registration or a physical device run.
