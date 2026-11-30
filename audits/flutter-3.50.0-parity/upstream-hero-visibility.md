# Hero preparation, flight, and settled visibility

Pinned `heroes_test.dart:396` and `:675` passed. The native
mounted test pushes through three pages using pointer taps. With an
ordinary PageRouteBuilder (not a Material route or an explicit fade),
each incoming endpoint has its final 40×40 layout on the first frame,
but does not paint. The source remains visible until the overlay
actually paints a shuttle on the next frame; only the shuttle paints
at both active checkpoints. The destination then paints in its own
route and the origin retains its mounted element without painting.
Native paint before the fix showed both endpoints on the very first
frame. The route transition builder now receives the completed
primary and dismissed secondary while the incoming destination is
being prepared invisibly, and returns to its live animations afterward.

Twenty-nine focused native tests passed, including surrounding
initial route focus, actual scoped and interrupted Hero flights,
and bulk replacement.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream \
  widgets/heroes_test.dart 'Heroes animate' 'Heroes animate should hide original hero'
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_hero_first_frame --test flutter350_hero_regression \
  --test flutter350_hero_interruption --test flutter350_navigator_bulk_replace \
  --test flutter350_navigation_initial_focus -- --test-threads=1
```

## Same-frame reveal and destination rebuild

Pinned `heroes_test.dart:615` and `:700` passed. A real pageless
popup is opened above two declarative pages; closing it and updating
the declared pages in the same frame brings back the original Hero.
The previous page and popup no longer paint, the popup
caller completes, and no shuttle leaks on the settled frame. This
covers the route and Hero behavior, not Material dialog styling.

A second mounted case explicitly changes the destination Hero's key
while its original instance is in flight, as the pinned mutating
route does. Subsequent native frames complete without a tree error
and settle with only the new endpoint painting, not the old endpoint
or overlay shuttle. All four checks in the focused visibility target
passed.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream \
  widgets/heroes_test.dart 'Heroes should unhide if no animation' 'Destination hero is rebuilt midflight'
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_hero_first_frame -- --test-threads=1
```
