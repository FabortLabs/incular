# Router: inherited lookup and platform messages
Pinned Flutter: `packages/flutter/test/widgets/router_test.dart` and
`packages/flutter/lib/src/widgets/router.dart` at
`ab2912035e160d9cad6306df307576da6128ebdb`.

| Flutter registration | Incular fixture | Compared behavior |
| --- | --- | --- |
| 176, Router.maybeOf can be null | `flutter350_widgets_app_router_defaults.rs` | A mounted builder without a Router gets no value from optional lookup; required lookup raises a structured FlutterError whose message starts with Router. A separate nested probe verifies nearest-ancestor selection and stable scope identity. |
| 867, PlatformRouteInformationProvider works | `flutter350_platform_route_push.rs` | Incoming JSON navigation messages first render `testRouteName` with `state`, then `newTestRouteName` without stale state. An explicit Incular application bridge binds the incoming platform stream to the retained provider. |
| 1069, RootBackButtonDispatcher works | `flutter350_platform_route_pop.rs` | An actual `flutter/navigation` `popRoute` method packet reaches the supplied root dispatcher, is handled without native fallback, and changes the visible route from `initial` to `popped` on the next frame. |

Verification: three unmodified Flutter tests and 26 selected Incular tests
passed, including the mount, listener, and channel regressions.
