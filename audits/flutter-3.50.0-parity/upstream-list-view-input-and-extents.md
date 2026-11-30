# ListView input and extent callbacks

All five selected `widgets/list_view_test.dart` originals pass on the
pinned Flutter engine; their native comparisons run in
`incular-widgets --test flutter350_list_view_input_and_extents`.

- :547 and :706: real touch flings make the vertical leading edge and
  horizontal trailing edge overscroll. An actual text-row tap reaches
  the child during the rebound and after it settles. Incular previously
  accepted the tap but stranded the list at about -44.37 px or 817.19 px
  instead of returning to 0 or 700. Releasing the hold now restarts
  zero-velocity settling outside either edge, without replacing a
  newer animation. Both leading-edge flings (80 at 1,000 px/s and 500
  at 5,000 px/s) and the horizontal 500 at 10,000 px/s are tested.
- :640: an in-range ballistic absorbs the tap that holds it, leaves
  the offset exactly unchanged after that tap, and accepts the next
  tap on the same row once idle.
- :1000: at 0, 10,000, 5,000, 4,700 and 5,300 px, the live dimensions,
  visible range, and newly built index sets match, including the small
  overlapping cache shifts. The native constructor requires a
  declared bound, so this fixture uses 200 rows; none of the selected
  cache windows reaches it. This compares the upstream assertions,
  not the API for an unbounded builder.
- :1131: all three incompatible pairs of fixed, prototype and
  callback extents are rejected in debug builds.
