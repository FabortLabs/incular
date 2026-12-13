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

The named push/pop (:34) and named replacement (:136) registrations ran
unchanged. The native app now accepts an explicit Flutter-compatible host
messenger through `WidgetsApp::with_platform_route_history`. A mounted app
selects single-entry history exactly once, then reports its initial route
and emits one update for each change of the top route name. Push, pop and
replacement are triggered by actual taps and checked against the decoded
`flutter/navigation` messages. Navigator route arguments are not history
state, and `replace` remains false even for named replacement. A pending
mode acknowledgement does not block the initial or later URI reports.

The native companion also checks that duplicating the current route name
and rebuilding the same app do not resend the latest URI. An unmounted app
cannot report subsequent controller changes. The plain Navigator (:98)
mounts its two declarative page configurations through a real RouteOutlet
and remains silent, even in an app with a connected host messenger. A
separate reentrancy probe confirms that an earlier observer which redirects
/A to /B cannot later send an obsolete /A update. The four native history
tests and six adjacent Router tests passed. Wiring this host messenger
into every embedder by default remains outside the verified behavior.

```sh
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_single_entry_route_history \
  --test flutter350_widgets_app_router_reporting -- --test-threads=1
```

## Unnamed routes do not publish a URL

The unchanged pinned :201 original passed: launching at `/home`
sends mode selection and exactly one URI message, then tapping to
push an anonymous route sends no further host messages.

Incular's mounted WidgetsApp now supports pushing an unnamed widget
above the current route without manufacturing a route name. The
native fixture taps the actual home screen to open it, observes no
new navigation messages, and taps the newly mounted screen to pop it
again without changing the host URL. Programmatic back through an
unnamed intermediate route suppresses the intermediate report, then
sends the correct named URI when it is revealed. A restart preserves
the named stack and never persists an unnamed entry; opening and
dismissing it does not write a new checkpoint.

The original pairs for platform messages. This does not claim the
anonymous Flutter PageRouteBuilder's transition API. All 16 focused
native history, initial-route, and Router reporting tests passed.
