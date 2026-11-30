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
