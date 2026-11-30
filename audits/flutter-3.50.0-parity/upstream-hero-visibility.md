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

## Pointer blocking, shuttle builders, and launch pads

Pinned :881, :2114, :2166, :2219, and :2287 all passed. The native
pointer case initially failed at the preparation frame: tapping the
old painted endpoint activated it through the invisible new route.
A preparing Hero route now blocks pointer hits on covered routes
while leaving their paint and retained state alone. Real pointer taps
are also rejected on the moving shuttle and accepted by its
destination after settling. Ordinary navigation pointer cancellation
and keyboard focus tests still pass.

The mounted custom-shuttle checks confirm that only the destination's
builder runs when both exist, the source's builder is the fallback,
and neither endpoint paints during the custom flight. Separate
launch pads receive their actual 40×40 and 62×62 endpoint sizes and
both paint at the same time as the default destination child in the
shuttle. All 39 targeted native checks passed.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream \
  widgets/heroes_test.dart \
  'Heroes are not interactive' \
  'Can override flight shuttle in to hero' \
  'Can override flight shuttle in from hero' \
  "toHero's shuttle builder over fromHero's shuttle builder" \
  'Can override flight launch pads'
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_hero_first_frame --test flutter350_hero_regression \
  --test flutter350_navigator_push_gestures --test flutter350_navigation_initial_focus \
  -- --test-threads=1
```

## Enabled, disabled, and nested HeroMode

Pinned :3504 and :3573 passed. On the first hidden measurement frame,
the source paints and the destination is still laid out. On the next
frame an enabled source yields a painted shuttle, whereas a disabled
source remains in its route and both endpoints paint normally without
a flight. Both cases settle with just the destination.

An authored pinned non-Material control confirms that a disabled
outer HeroMode prevents a nested enabled mode from opting back in.
The native nested case previously started a shuttle in error. Effective
eligibility now follows the enclosing scope, and a mounted toggle
turns off eligibility without replacing the original element.
All 25 focused native checks passed.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream \
  widgets/heroes_test.dart 'Heroes in enabled HeroMode do transition' 'Heroes in disabled HeroMode do not transition'
bash audits/flutter-3.50.0-parity/run-reference-linux.sh probe nested_hero_mode_test.dart
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_hero_first_frame --test flutter350_hero_regression \
  -- --test-threads=1
```

## Inherited safe-area padding in the default shuttle

The authored neutral reference and native tests place a small marker
according to the mounted shuttle child's MediaQuery. Before the fix,
the first native push sample used the overlay's inset and padding
(5, 3), rather than the destination inset with the source padding
(44, 12). The default shuttle now samples both endpoints, interpolates
only safe-area padding, and preserves the destination's other fields.
At the initial, half, and settled push checkpoints the top padding is
12, 24, 36; an ordinary pop reverses it to 36, 24, 12. The inset
stays 44 on the push and 7 on the pop. An explicit shuttle builder
continues to inherit the overlay's values (5, 3) in both directions.
These authored controls do not add upstream registration credit.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh probe hero_shuttle_media_padding_test.dart
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_hero_shuttle_media --test flutter350_hero_first_frame \
  --test flutter350_hero_user_gesture --test flutter350_hero_interruption \
  -- --test-threads=1
```

## A grid image stays aligned when its route's padding source changes

Pinned :3841 and the neutral Flutter fixture passed. The native
image starts with 50 pixels supplied by an outer header in one
route; the other route supplies those same pixels through
MediaQuery and a default GridView. At the 1 ms sample the old
native grid already shifted the image up to y=49.833 rather than
holding y=50. GridView now consumes implicit padding only along
its scroll axis, leaves cross-axis padding and other media
values for descendants, and gives each actual viewport its own
fallback position. That last point matters when Hero reuses a
declaration in the overlay and on a route.

The mounted normal image now holds y=50 within 0.1 logical pixels
through launch, all intermediate samples, and settlement in both
directions. The actual GridView viewport also retains its identity
when clip behavior changes; explicit padding, scrolling,
virtualization, layouts, and keep-alive controls remain green.
Seventeen focused native checks passed.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/heroes_test.dart \
  'smooth transition between different incoming data'
bash audits/flutter-3.50.0-parity/run-reference-linux.sh probe hero_grid_media_geometry_test.dart
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_hero_grid_media --test flutter350_grid_controller \
  --test flutter350_grid_view_cache --test flutter350_scrollable_grid \
  --test flutter350_regular_grid_layout --test flutter350_list_grid_clip_behavior \
  --test flutter350_local_keep_alive -- --test-threads=1
```
