# Hero layouts and retained lifetimes

Pinned :1675, :3317, :3352, :3911, and :3925 passed. The mounted
native equivalents exercise five separate boundaries:

- The same state setter survives the outbound Hero placeholder, and
  exactly one stateful child label is exposed during and after each
  flight. The pre-fix fixture failed because the source child's state
  was unmounted. Keeping a stable constraints wrapper preserves the
  child while its endpoint changes from ordinary layout to a tight
  offstage placeholder.
- A three-page declaration jumps from home to the last route while
  its previous route has no layout. The first moved back frame lays
  out that route; the following frame paints the shuttle, and commit
  leaves only the middle route visible. This compares the
  Navigator's layout behavior, not Cupertino chrome.
- Removing the departing Hero before pop still restores the arriving
  Hero without leaking a shuttle.
- A real Text child under tight zero dimensions leaves its Hero at
  the expected centered, zero-sized box.
- Shrinking the mounted Navigator from 600 to 500 logical pixels
  during a flight preserves the same 100×100 shuttle element.

Twenty-nine focused native checks passed across layout and state,
gesture, media, paint, and interruption.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/heroes_test.dart \
  'Stateful hero child state survives flight' \
  'Check if previous page is laid out on backswipe gesture before flight' \
  'In a pop transition, when fromHero is null, the to hero should eventually become visible' \
  'Hero does not crash at zero area' \
  'Hero does not resize when its Navigator resizes during flight'
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_hero_layout_lifetime --test flutter350_hero_shuttle_media \
  --test flutter350_hero_first_frame --test flutter350_hero_interruption \
  --test flutter350_hero_user_gesture -- --test-threads=1
```

## Initial navigation, replacements, and global keys

Pinned :2474, :2791, :2873, :2975, and :3142 passed. The native test
mounts a named non-default history without starting a shuttle, and
confirms only the requested page's label is visible. In the other
scenes a 200×200 source flies to a 100×100 destination after a push
replacement, after inserting two pages in the same update, and
after replacing an unrelated lower page. Geometry at 100 ms is
166.67×166.67 in every case, so the larger intermediate page cannot
be substituted as the source.

Before the fix the departing Hero did not paint on the invisible
measurement frame of a push replacement or of a declaration that
also replaced a lower page. The outlet keeps the previous top
painted when a replacement is animating, even if that previous
route has no controller. For a declarative Hero preparation it also
preserves that source when the delegate completes it immediately.
All pending results and stack membership remain separate from its
temporary presentation.

A distinct native global key tracks each actual stateful endpoint.
On the send and return, the original mounted element and its
mutated state survive without a duplicate registration. All 48
focused native checks passed, including secondary route animation,
bulk replacements, and declarative interruption.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/heroes_test.dart \
  'Handles transitions when a non-default initial route is set'   'Heroes fly on pushReplacement'   'Can add two page with heroes simultaneously using page API.'   'Can still trigger hero even if page underneath changes'   "From hero's state should be preserved, heroes work well with child widgets that has global keys"
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_hero_page_transactions --test flutter350_navigator_replacement_secondary \
  --test flutter350_navigator_interrupted_pages --test flutter350_navigator_bulk_replace \
  -- --test-threads=1
```

## Intrinsic image sizing and controller memory events

Pinned :3202 and :3904 passed. Incular lays out and paints a real
decoded square image without explicit image dimensions, then
constrains it only through its parent's 100-pixel width. When a
back gesture interrupts the entrance and is nearly complete,
the image stays within 0.01 logical pixels of its original
100×100 rectangle, and the neighboring Row child remains
aligned with its right edge. The committed gesture restores the
same rectangle exactly.

The debug memory registry reports one HeroController creation and
one disposal with the same identity and widget library. Cloning
the Rust handle does not allocate or emit a second controller;
disposal occurs when its final owner is released. Twelve focused
native checks passed.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/heroes_test.dart \
  "Hero works with images that don't have both width and height specified" \
  'HeroController dispatches memory events'
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_hero_image_intrinsics --test flutter350_hero_layout_lifetime \
  --test flutter350_hero_user_gesture -- --test-threads=1
```
