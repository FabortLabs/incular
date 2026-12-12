# Accessibility focus after popping a route

Both original iOS variants in `widgets/navigator_test.dart` passed
against the pinned reference:

- **:5227**: after incoming `didGainFocus` records node 5 on the
  current route, the last `flutter/accessibility` message following
  dialog closure has the expected focus envelope for that node.
- **:6432**: a thrown focus-send failure is reported as one framework
  error with library `widgets library` and context
  `while restoring focus in the navigator`.

Flutter records the last assistive-technology focus separately from
keyboard focus. Restoration waits for the covering route's disposal;
the source additionally delays the Android send by 300 ms. Neither
the visual exit start nor keyboard focus restoration is the send
boundary. The tests above exercise iOS framework transport on Linux,
not physical VoiceOver on an iPhone.

Incular's native regression mounts a live route with distinct
semantic and keyboard-focus targets, dispatches a real semantic
DidGain action, covers it with a second route, and pops through the
exit animation. The semantic target remains available afterward and
keyboard focus returns to its own target. It does not manufacture a
second incoming DidGain callback. This verifies the separation, not
the missing outbound focus request.

Before the explicit binding below, the typed `SemanticsService`
could send the focus envelope, but the route did not connect to a
native host request. A fix needs per-route capture, delivery after
committed disposal and semantic publication, and distinct iOS and
Android host timing.

## Incoming channel

The platform binding now decodes the pinned StandardMessageCodec
`didGainFocus` notification and updates an observable node ID scoped
to that binding. Both the Flutter reference probe and the Incular
test see exactly `[5, 8]` for reports 5, 5, an outgoing `focus`
envelope, and then 8. Losing focus is not a Flutter framework
notification on this channel and does not erase 5. Incular also
checks malformed packets leave the current ID intact. This is
incoming transport alone; it does not exercise returning to a route.

## Explicit iOS embedder binding

`RouteOutlet::bind_ios_accessibility_focus` connects the retained
outlet to an embedder-provided binding and focus request sink.
Popping a covering route now queues the underlying route's last node:
the request waits for a successful frame that no longer contains the
exit, then runs outside outlet borrows. The registered callback can
use `SemanticsService::restore_route_focus`, which preserves the
original async transport error and reports the Navigator's library and
context. Replacing instead of popping does not request focus, and a
browser-hosted runtime never issues the iOS request.

The mounted iOS-policy tests compare exact wire maps via the real
StandardMessageCodec, check the delayed until-disposal checkpoint,
and inject one asynchronous rejection. No second semantic-gain or
keyboard-focus notification stands in for the return request.
Both registrations remain partial for the default shipping app:
the built-in UIKit shell does not automatically wire this adapter to
VoiceOver.

## Android delay

A separate pinned Flutter probe exercises a real zero-duration route:
the previous focus is not requested at disposal or 299 ms later, and
the exact node-5 envelope is sent at 300 ms. Incular's explicit Android
bridge begins its 300 ms delay only after the closing route stops being
presented. The mounted regression lets more than 300 ms elapse with
the route still exiting and confirms no send, then verifies delivery
after disposal without another render frame. Unbinding the embedder
while the timer is outstanding suppresses delivery to the old host.
This uses a window-owned timer, not animation-frame polling. Android
device integration is still separate; this authored case adds no
paired-registration credit.

## A newer screen invalidates a queued return target

The authored pinned overlapping-route probe records the exact
Flutter focus envelope when a third route is current at delivery.
Both iOS and Android still send node 5 if the third route covers the
return target before disposal. Android also sends node 5 when the
third route appears after disposal but before the 300 ms timer fires.
All three Flutter host-channel variants passed. This does not establish
that the operating system gives the hidden node actual focus.

The explicit native iOS binding already suppresses a return request if
the target is covered before the exit commits. The Android regression
reproduced a stale node-5 request when a new route took over after the
timer was armed. The native delivery now requires the same active-route
generation and the same last focus report that were present at queueing.
It neither sends to a newly covered route nor overrides a newer focus
report on the current route. Undisturbed restores still fire without a
new frame, and host unbinding still disables an outstanding request.
Nine focused native checks passed. Suppressing the outdated request is
an intentional host-level difference, not a change to the verified
ordinary Flutter return timing or a device-bridge claim.
