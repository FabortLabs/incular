# Pointer input between Navigator push and the next build

The unchanged Flutter 3.50.0 navigator registrations :544 and :659
both passed. A push blocks a new tap on a previous route even before
the next build. It also cancels a contact that was already down on
the previous route, so releasing that contact cannot activate it.

Both mounted native controls reproduce the opposite behavior. The
pushed route is already current logically but hasn't built; the old
target is intentionally still on screen. In both cases Incular logs
["left", "right"] instead of ["left"]. The first control confirms the
right button is otherwise interactive, and the second uses two real
contact IDs. No frame runs between the opening tap and the old-route
input. Run the focused ignored tests to reproduce the gap. Neither
registration counts as paired.
