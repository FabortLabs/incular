# Scrollable axis modifiers

Pinned Flutter `ab2912035e160d9cad6306df307576da6128ebdb`
passed the four cases at `widgets/scrollable_test.dart:629,652,675,703`
on all six target-platform variants (Android, Fuchsia, iOS, Linux,
macOS and Windows). The native runtime fixture exercises the equivalent
platform policies through key down/up events and through the ordinary
positioned-wheel ingress and metadata-bearing pointer packets.

- A vertical mouse wheel over a horizontal view leaves it at zero.
  While either Shift key is held, a 20-pixel sample advances it to
  20. After release, the same sample leaves it at 20.
- A trackpad preserves both axes even while Shift is held. A purely
  vertical sample never moves the horizontal view. The additional
  positive control sends horizontal trackpad input and moves it to 20.
- Custom left Alt replaces both default Shift keys. It moves the
  horizontal view, while right Alt, Shift and no modifier do not.
- The configured Alt still works with Space held at the same time.

The native configuration accepts physical keys (including sided
modifiers) or logical keyboard values. An empty configured list disables
axis flipping. An authored regression updates the inherited policy
while Alt is down without remounting the scroll position.

Previously the desktop position-only path treated a vertical wheel as
horizontal when there was no vertical scroller, and separate nested
viewports could consume the same host sample. Host wheel samples now use
single-claim routing, while Incular's explicit widget-tree scroll
distance command retains its existing convenience behavior.

Focused native run: 38 passing checks across axis modifiers,
hit behavior, keyboard dismissal, position activity and pointer input.
