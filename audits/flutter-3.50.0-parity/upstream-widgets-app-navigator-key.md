# WidgetsApp navigator key

The pinned widgets/app_navigator_key_test.dart:16 passed. A key on
the mounted named-route navigator resolves its actual controller,
not an unrelated keyed node or an unmounted app specification.
Removing the key makes lookup return no state, and restoring it
finds the new navigator at the generated home route. Using the
resolved controller to push a route actually changes the mounted
UI, and a retained descriptor with the same key keeps that route.

Native lookup is scoped to a specific widget tree. Navigator keys
do not change independent ownership of explicitly retained native
controllers and do not key a Router branch. Constructs whose
builder discards the navigator also expose no state. Eight focused
native cases passed, including startup and unknown-route controls.
