# Programmatic draggable sheet motion

The six selected pinned Flutter test instances passed.
The Incular comparison uses the real Runtime scheduler in
`incular-runtime --test flutter350_draggable_sheet_geometry`.

Incular previously required the caller to advance a returned
`DraggableSizeAnimation` by hand. A mounted controller now drives the
animation on the frame clock, even if the caller ignores the handle.
A caller can still take over the clock explicitly without rewinding
or double-ticking. Generation ownership makes completion, replacement,
and detach distinct, and old tickers stop requesting frames.

- :934: jumps and 200 ms linear animations reach .6, .4, .8 and the
  .25 clamp. After a large fling, neither command changes the inner
  list's pixels, and the same rows stay visible. The Dart test also
  requires exactly two pumps for a jump and four for an animation;
  the native next-frame demand needs one and three respectively.
  This remaining pump-count difference is a paired mismatch.
- :1141: a programmatic sheet animation cancels the inner ballistic,
  keeps its pixels intact and lands at .9 without hiding row 1.
- :1180: the mounted animation reads .75 after 100 ms, then a real
  60 px downward drag interrupts it and lands at .65.
- :1216: a second animation replaces the first and reaches .5 at its
  midpoint; a jump then replaces the second and leaves the sheet at
  .6. Retaining a stale handle cannot move the new activity.
- :1533: removing the sheet after the first animation frame detaches
  the controller, ends its frame demand, and marks the handle interrupted.
