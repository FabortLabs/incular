# Window environment observers

Five pinned Flutter 3.50.0 `widgets/binding_test.dart` observer
registrations passed (:920, :966, :989, :1012, and :1035). Each
native companion sends a real retained window event and observes
exactly one structured report between the failing listener and the
next listener. The latter sees the committed normalized setting;
the mounted root also reads it on the next frame.

The cases verify 800×600 physical pixels at 2× becoming 400×300
logical pixels, a 1.375 text scale, dark brightness, simultaneous
accessibility flags as one notification, and preservation of the
ordered locale preferences. A grouped update tests ordering,
unchanged-state suppression, and unsubscription. All 27 focused
native tests passed, including prior geometry, text scaling,
view focus, and environment invalidation tests.
