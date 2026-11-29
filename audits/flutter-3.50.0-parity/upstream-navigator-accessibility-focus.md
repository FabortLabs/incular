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

The existing typed `SemanticsService` can send the focus envelope,
but the route does not connect its remembered semantic focus to that
transport (or to a native host request). :5227 is partial; :6432
remains open because there is no routed send to fail. A fix needs a
per-route capture, delivery after committed disposal and semantic
publication, and distinct iOS and Android host timing. Do not
replace that with moving keyboard focus or calling the gain handler.

## Incoming channel

The platform binding now decodes the pinned StandardMessageCodec
`didGainFocus` notification and updates an observable node ID scoped
to that binding. Both the Flutter reference probe and the Incular
test see exactly `[5, 8]` for reports 5, 5, an outgoing `focus`
envelope, and then 8. Losing focus is not a Flutter framework
notification on this channel and does not erase 5. Incular also
checks malformed packets leave the current ID intact. This is
incoming transport coverage; the Navigator still needs to consume it
and connect the return request to a host surface.
