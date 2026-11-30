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

**Remaining:** the shipped Android Activity still registers its
Android 13 callback unconditionally and forwards only final Back.
It needs to honor the mounted availability state and forward
Android 14 start, progress, cancellation and commit. The five
cases remain partial until the shipping path is verified.
