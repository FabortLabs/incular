# Android predictive Back ownership

The unchanged Android variants in `widgets/navigator_test.dart`
(:5359, :5370, :5447, :5524, :5563) passed on the pinned Flutter
framework harness. This checks the framework's request to the platform;
it does not run Android's activity or system gesture animation.

The native mounted fixture `flutter350_android_back_ownership.rs`
checks the same five visibility and ownership sequences against the
view's actual current routes. A lone route does not claim Back. An
additional route claims it until the stack returns to root, using both
real taps and the platform pop-route entry point. A vetoing, mounted
PopScope still owns Back with a one-route stack; changing the same
scope's permission makes the ownership alternate in both directions.
The incomplete Android integration is not simulated by substituting
keyboard focus or by pushing phantom routes.

The compatibility SystemNavigator command sends a JSON method call
on `flutter/platform` with the exact method name and bool argument,
on native Android only. The runtime and mobile engine can now query
the actual mounted view's Back availability and deliver predictive
Back stages to one window.

## Shipping host and nested ownership

The Android Activity now registers Back only while the framework owns
it, preserving the system's back-to-home transition at an unguarded
root. The Android 14 callback forwards start, progress, commit and
cancel. Ownership is sampled after frame work and the host gets the
initial value and changes, without polling on pointer input. A commit
without an interactive follower calls ordinary pop-route once, not a
synthetic physical key. Unit checks verify registration edges, phase
decoding, coordinate conversion and unsupported phase rejection.

Both pinned runtime instances of :5604 passed, as did :5705. The native
scenes drive actual mounted nested outlets using both Back mechanisms
and show the expected page at each step. A veto in the deepest active
PopScope leaves ownership true and prevents a fallthrough pop of the
outer route; re-enabling it resumes the inner-then-outer Back order.
Separate controls verify that a committed followed gesture and its
unfollowed fallback each remove at most one route.

Nine mounted ownership and gesture tests, seven mounted PopScope tests,
five nested-back tests, seven platform command tests and two Android
bridge unit tests passed. The complete Kotlin shell compiled with
Kotlin 2.1.0 against Android API 35; the JNI descriptors were checked
in the compiled classes. The actual Rust Android backend passed
cargo check for aarch64-linux-android with NDK r27c. These pair the
framework ownership assertions, not the visual system animation on a
physical Android device. No emulator or device test was run.

## Declarative page stacks

Pinned Android registrations :5833, :5946 and :6032 passed. The mounted
native tests use a root PopScope and a nested keyed page Navigator.
They verify ownership when adding a page by touch, popping it through
the system, vetoing a pop, directly removing the vetoed page, and
startup with a preexisting two-route history. An explicitly allowed
PopScope reports exactly one successful invocation per system Back and
per UI tap, and none while entering or mounting the page.

All twelve native Back ownership fixtures passed. Neither the default
Android scroll or system animation nor a physical device was used as
a substitute for these framework-level assertions.

## Activity recreation

The native engine and mounted routes survive a same-process Activity
replacement, but the outgoing Activity unregisters its Back callback.
The next frame now sends ownership to the replacement even if the
boolean has not changed. The bridge regression covers active child,
Activity replacement, unchanged active child, another unchanged frame,
then root fallback. It expects true, true, no duplicate, and false.
All three Android bridge tests and the aarch64 Android check passed.

The device follow-up is to recreate an Activity over a retained child
in the same process, verify the first real edge gesture pops only the
child, and verify the next root gesture previews the operating system.
This adds no new scored Flutter registration.

## Activity readiness and predictive Back publication

The unchanged `widgets/app_test.dart:946` passed under Flutter's Android
target variant. Its mock platform channel receives no initial message,
receives ownership changes when resumed or inactive, and receives none
after detachment. Flutter treats paused and hidden as attached for this
policy; neither is equivalent to detached.

Incular's Android bridge now starts unclaimed and waits for the current
Activity's first lifecycle notification before publishing route ownership.
It does not issue a redundant release at startup. Resumed, paused and
stopped notifications leave the Activity attached. Destruction clears
the bridge before later frames can publish, and the Kotlin Activity
still unregisters its own native callback. An obsolete Activity cannot
clear the replacement's bridge. A replacement can claim a still-active
retained route once it becomes ready, without replaying any detached
choices.

Five focused bridge tests passed. The new integrated Linux test feeds
the actual Android bridge a mounted WidgetsApp's Back ownership after
real frames. It changes the root veto before the Activity is ready,
when resumed, when inactive, while detached, and again after replacement.
Unattached changes are silent; each attached ownership transition
publishes once and duplicate frames do not publish. The new Activity
receives the current mounted veto rather than replaying old changes.

The unchanged :946 passed again. It is a paired difference for
transport and coalescing: native queries committed route state, while
Flutter forwards navigation notifications to the method channel.
This does not certify physical Android callback timing.
