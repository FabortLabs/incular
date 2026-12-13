# Triple-click drag direction across widget boundaries

The three pinned cases in `widgets/selectable_region_test.dart:2368,2449,2541`
passed. In the mounted native fixture, actual mouse events extend a
logical paragraph selection through three text widgets, including their
line terminators. The start, end, and selected text are checked after
every move, including a forward-to-backward switch and release.

Returning from an earlier widget to the original paragraph preserves
a backward range. The previous Incular code selected the same text
but reversed its directed offsets from 58→43 to 43→58 in this step.
The current active edge remains stable until the drag crosses the
opposite edge. Moving back from later widgets instead keeps the forward
range, with neither neighboring widget accidentally still selected.

Thirteen focused native tests passed. Inline WidgetSpan drag cases
are tracked separately.
