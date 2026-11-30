# Reorder proxy styling and nested scroll constraints

The pinned `widgets/reorderable_list_test.dart` ran the inherited-style case
at :401 and both identically named nested-list cases at :505 and :561.
The reference reported both registrations separately and passed them.

- **:401:** A one-item sliver inherits white text and a blue icon. Dragging
  the item by 50 pixels and then releasing moves the label from y=0 to y=50
  and back to y=0. Both the pinned framework and the native test preserve
  the applicable text and icon colors across all three phases. The native
  test inspects the actual glyph and filled path paint commands rather than
  reading requested style values. Before the fix Incular's path icons did
  not resolve `IconTheme`.
- **:505 and :561:** Both originals build ten rows, each containing a
  shrink-wrapped three-line list with clamping physics and a 50-pixel top
  media inset. They exercise a 50-pixel drag without lifting the pointer.
  The native regression also checks that the keyed row stays mounted,
  preserves its dimensions, moves exactly 50 pixels, and keeps all three
  lines in order without an overflow.
