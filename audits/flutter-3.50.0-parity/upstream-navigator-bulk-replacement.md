# Bulk removal, slide, and Hero source selection

All four group-qualified cases in pinned Flutter
`widgets/navigator_replacement_test.dart` pass. The original
previous-top paint remains visible at 100ms while the incoming
route slides in, then only the new route paints. Native checks
actual draw colors and the destination's moving geometry.

For the Hero cases, the bulk predicate keeps home and removes the
preceding /a. When /a has the Hero, the native destination
shuttle really paints and its measured x and y both lie strictly
between the source and destination at 16ms. Without a Hero on /a,
there is no shuttle: the destination stays at x=100 and slides
above y=100, even though the retained home route has a matching
Hero. Both cases settle with only the destination Hero paint
and the original layout position. These three registrations
are paired matches.

The observer registration is partial. The native callbacks confirm
push, top-down removal, each removed route's remaining predecessor,
and the final mounted routes across both a full and partial removal.
The previous pushed route is supplied in the separate ActiveRouteChanged
event; there is no direct previousRoute payload on Incular's Pushed.
No pretend Flutter callback was fabricated to match the string log.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream \
  widgets/navigator_replacement_test.dart \
  'pushAndRemoveUntil notifies appropriately' \
  'pushAndRemoveUntil triggers page transition animation for pushed route' \
  'pushAndRemoveUntil Hero transition triggers when preceding route contains hero, and predicate route does not' \
  'pushAndRemoveUntil Hero transition does not trigger when preceding route does not contain hero, but predicate route does'
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_navigator_bulk_replace -- --test-threads=1
```
