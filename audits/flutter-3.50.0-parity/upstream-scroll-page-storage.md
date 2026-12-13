# Scroll position restored through an ancestor PageStorageKey

The pinned `widgets/scroll_controller_test.dart:327` registration
passed. The native mounted counterpart gives every ListView a new
retained key, keeps the PageStorageKey on a shared ancestor, and uses
a new controller with each rebuild. Item 2 starts at the origin with
the first controller's initial offset 200. After a jump to 2000,
Item 20 remains at the origin when the second controller would
otherwise start at 25. With `keep_scroll_offset(false)`, the third
controller instead uses 100 and shows Item 1 at the origin.

The storage binding reads the nearest bucket and uses the entire
ancestor key path, not the ephemeral viewport identity. A valid stored
position replaces the pending initial offset instead of losing to
it on a subsequent metrics pass. Existing explicit storage keys
also use this startup ordering. Native controls verify separated
nested branches, the nearest bucket boundary, and that neither a
detached controller nor an opted-out viewport can overwrite the record.

## Bound storage changes without resetting mounted pixels

Two authored pinned tests cover a live bucket replacement and moving
a globally keyed list between addresses. Replacing bucket A with
bucket B seeded at 50 keeps the live viewport at 200. Its next jump
to 500 saves in B only. Fresh mounts recover 200 from A and 500 from
B. Structural reparenting also keeps the keyed element and pixels;
Flutter rebuilds its ScrollPosition instance in that case, while
Incular retains its native metric lease.

The automatic save path resolves the bucket from the live inherited
context at each settled save. Topology changes replace that context
and the address without running startup restoration. An explicit
descriptor key likewise switches destinations without jumping to an
old value. Both pinned controls and all eight targeted native tests
pass. This strengthens the existing storage pairing without adding
another upstream registration.

## Returning to a retained or unmounted route

The pinned `widgets/scroll_position_test.dart:168` original passed
unchanged. The mounted native comparison starts with exactly rows 1–7
visible at 110 px, jumps to 1,000 px (rows 10–15), opens a different route
with the same storage key at its own 110 px, and pops. The home viewport
is already at 1,000 px on its first returning frame. When
`maintainState` is false its old body was actually unmounted and the
returning row has a new element identity; with maintained state it keeps
the same element. A later visit to an identically named, newly pushed
route starts from its own initial value, not the popped route's saved
position.

Before the fix, a returning unmounted body reset to 110 px. RouteOutlet
now supplies a separate bucket for each route lifetime, and the explicit
storage subscription belongs to the mounted body rather than a reusable
widget descriptor. Remounting restores the offset; retirement removes the
old subscription and eventually the route bucket.

The native fixture uses one controller per route because Incular's metric
writer is exclusive. Flutter's original shares one controller across
independent positions; the comparison is paired with that distinction.

```sh
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_route_scroll_memory --test flutter350_scroll_page_storage \
  --test flutter350_navigation_initial_focus --test flutter350_navigator_named_settings \
  -- --test-threads=1
```
