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

The unchanged :416 nested original ran on Linux; its Android-only
platform-message assertion is not active in that run. In the native
portable fixture an inner root declines Back, the outer root veto
claims it without popping, and changing the veto to allow makes Back
bubble. Four focused native cases and 30 nearby widget controls passed.

Both registrations stay partial. The portable dispatcher report is
not the Android host message `SystemNavigator.setFrameworkHandlesBack`,
and the nested native fixture uses an explicitly bound portable
dispatcher rather than claiming automatic platform setup.
