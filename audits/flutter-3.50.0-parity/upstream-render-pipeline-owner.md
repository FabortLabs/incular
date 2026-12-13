# Render pipeline owner lifetime and invalidation

Pinned Flutter: `ab2912035e160d9cad6306df307576da6128ebdb`. The five selected `rendering/object_test.dart` registrations passed on the Linux reference.

- :18, allocation lifecycle: Incular's actual retained owner is `WidgetTree`. It now emits `rendering/WidgetTree` creation and disposal for that owner, with one stable allocation ID through frame work and replacement of its root. It used to emit neither event. The token follows the real owner's lifetime, not a test stand-in or owner handle, and is compiled out of release builds.
- :25, pending layout: after an initial layout, a constraint change dirties a live render object without replacing or immediately resizing it. The next layout flush changes its size from 20×20 to 5×20 and clears the invalidation. Incular exposes a retained dirty flag rather than Flutter's raw pipeline list.
- :39, pending paint: after a first layout and paint, invalidating the attached repaint boundary marks paint only. Flushing paint re-records the commands, clears the mark and does no additional layout.
- :55 and :119 are reference-only. A raw independently attached render object's semantics invalidation and an unowned render object that can be explicitly marked are not exercised by the native fixtures.

The focused native target passed all three tests after the lifetime fix. Before the fix the layout and paint cases passed, but constructing the real tree did not deliver the creation event.
