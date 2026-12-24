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

## Incular

`Runtime::accessibility_focus` is the counterpart of Flutter's
`ServicesBinding.accessibilityFocus`. The Android and iOS bridges report
the node a reader moves to, with or without a handler on it. An outlet
follows it from its first frame, so an app configures nothing.

Popping a route queues the last node read on the route below. After a
frame without the closing route, iOS gets `SemanticsEvent::Focus` for that
node at once and Android 300 ms later, from a timer that needs no frame.
The bridges turn it into a layout change with the node, and into a view
focus event. Desktop and browser windows send nothing, as Flutter's switch
over `defaultTargetPlatform` does. Replacing a route is not returning.

`flutter350_navigator_semantic_focus.rs` checks the times, keyboard focus,
which is another kind, and that the reader is not told of a focus it did
not report itself. It drives the runtime, not VoiceOver or TalkBack.

- **:5227** is a match.
- **:6432** stays partial. Hosts take the request from a queue, which
  cannot fail, so there is no transport error to report.

## A newer screen invalidates a queued return target

Flutter sends the request even if a third route covers the target before
the exit ends or, on Android, during the 300 ms. All three host-channel
variants of an authored probe passed on the pinned reference. Incular drops
the request then, and when the reader moved on by itself. This is an
intentional difference: the item cannot be read behind another page.
