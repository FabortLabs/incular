# Linked scroll positions and interrupted physical contacts

Both pinned Flutter 3.50.0 originals
`widgets/linked_scroll_view_test.dart:386, :464` passed at
`ab2912035e160d9cad6306df307576da6128ebdb`. The fixture defines its own
linked positions to test whether the framework permits app-defined
scroll drivers. The native counterpart uses the real drive delegate and
gesture entry point with an equivalent fixture, not a built-in linked list.

- A fast fling moves the first viewport to 764 px without moving the
  second. A later forward drag beyond the first extent moves the second
  to 764 px; reverse overflow from the second can move the first.
  Drags in the non-linked directions stay on their own positions.
- Two held touches in separate viewports independently reach offsets
  270/0, 270/270, 540/540, and back to 270/270. Moving the second past
  its start takes the first through 220, 170, and 120 px. The earlier
  first-view touch no longer moves it, even though its finger is still
  down. Each checkpoint also checks the intersection of mounted row
  geometry with the corresponding viewport.
- Before the fix, that stale touch incorrectly applied another 270 px,
  leaving the first viewport at 390 px instead of 120. An explicit
  external activity now retires the previous contact generation.
  Ordinary animation or other nonexternal takes of the notification
  bracket retain their prior semantics. Completing or dropping a stale
  contact does not close the newer owner's activity.

An authored Flutter instrumentation run confirmed the pixel offsets
alongside the unchanged visibility assertions. Twenty focused native
tests passed across linked scroll, ordinary fling, two-dimensional
touch and owned activity. The comparison does not claim Dart subclass
identity or the global parent-position enumeration API.
