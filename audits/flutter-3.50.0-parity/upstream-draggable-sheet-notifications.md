# Draggable sheet scroll notifications

All three pinned registrations passed. The native test uses actual
notification listeners around the mounted list and the Flutter test
gesture cadence, including 100 ms settling frames.

- :843: an extent-only fling publishes a list Start and End but no
  list UserScroll or Update. Incular used to publish UserScroll at
  both ends even though only the sheet's height changed. The drive
  delegate now distinguishes a resize sample from a list-scroll
  sample before reporting direction.
- :865: a fling that grows the sheet and then moves its contents
  reports Start, UserScroll, exactly five Update events, End, and the
  final idle UserScroll. The assertion uses the pinned test's 100 ms
  settle cadence; a 16 ms display cadence legitimately samples more
  updates.
- :892: a mounted extent listener receives actual gestures on both
  routes and every extent notification preserves the configured
  `should_close_on_min_extent: false`.
