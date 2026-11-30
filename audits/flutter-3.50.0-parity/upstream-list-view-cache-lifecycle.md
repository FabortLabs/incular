# ListView cache lifecycle

Five selected `widgets/list_view_test.dart` originals passed on
pinned Flutter 3.50; all five mounted Incular tests also ran in
`incular-widgets --test flutter350_list_view_cache_lifecycle`.

- :149: a centered empty fixed-extent list lays out successfully; the
  native check also verifies attachment and 600 px viewport dimension.
- :158: the first colored row receives exactly 200 px. Real touch
  drags show rows 0–2, then 1–4, then 0–3 as in Flutter.
- :202: neither 2,025 nor 975 px jump builds synchronously. At frame
  time both frameworks initially build 0–4, then build 8–14 after the
  forward jump. The backward jump builds the same five rows but in
  order 7, 6, 5, 4, 3 on Flutter and 3, 4, 5, 6, 7 on Incular.
  This observable builder order is a paired mismatch.
- :283: a fixed-extent list grows from zero to two to five rows under
  the same 600 px constraints, with no stray visible children.
- :334: a centered zero-size list still materializes its offstage
  padded row in the cache. Native geometry puts it at (408, 308).

## Clip requests and changing axis

Five further pinned originals passed. The native check captures real
paint commands for all four cache/overflow combinations. A 500 px
cache materializes every child in a 200 px viewport, but that alone
neither causes nor suppresses clipping.

- :520 and :779: the natural and fixed overflowing lists each emit a
  single hard-edge rectangular clip, precisely the centered 800 × 200
  viewport at (0, 200).
- :763 and :807: on the same constraints the natural and fixed lists
  with one 100 px row emit no clip.
- :855: rebuilding the same controller's viewport from horizontal to
  vertical and back publishes main-axis dimensions 100 → 200 → 100
  and the correct axis in each frame.
