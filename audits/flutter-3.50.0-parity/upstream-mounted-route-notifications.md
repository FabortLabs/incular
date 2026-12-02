# Platform route-information notifications from mounted widgets

Reference: Flutter `ab2912035e160d9cad6306df307576da6128ebdb`,
`packages/flutter/test/widgets/route_notification_messages_test.dart`.
All five unchanged reference cases passed.

## Router URL and state

For :254, the native fixture mounts a real WidgetsApp with a Router, identity
parser and PlatformRouteInformationProvider. The initial frame builds
`initial`; the next frame removes it and builds `update` after the delegate
changes its configuration. Each frame notifies the platform only after
layout and produces precisely two decoded JSON method calls on
`flutter/navigation`, in order:

1. `selectMultiEntryHistory` with null arguments.
2. `routeInformationUpdated` with the relative URI, null initial state or
   string state `"state"` after the update, and `replace: false`.

The fixture records the actual messenger output, rather than manually
calling the reporting provider. All six focused `platform_route_history`
tests passed.

## Single-entry navigation cases

The other four originals exercise Flutter Navigator rather than Router:
named push and pop (:34), the default opt-out for a plain Navigator (:98),
named replacement (:136), and silence when a nameless route moves to the
top (:201). Their reference phase passed. These require separately checking
single-entry startup, opt-in, transitions, duplicate suppression and
nameless routes through the mounted host. This Router probe earns no
credit for those cases.
