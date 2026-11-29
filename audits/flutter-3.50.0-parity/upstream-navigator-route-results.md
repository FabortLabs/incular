# Flutter 3.50.0 Navigator route results

Pinned Flutter revision: `ab2912035e160d9cad6306df307576da6128ebdb`.

## Imperative removal

Both unchanged originals in `widgets/navigator_test.dart` passed.

- :1775: a real touch interaction on the mounted home route pushes
  /A and returns a pending typed result. Imperative removal completes
  its caller with B and the next retained frame has the home route.
- :1818: a real touch interaction on /A pushes /B. Before presenting
  /B, the test removes the route immediately underneath it. The
  caller of /A receives A, but /B's separate result remains pending.
  /B remains active and is mounted in the following retained frame.

Besides the two mounted cases, 92 focused core navigation checks passed.
They include the wrong-type/no-mutation and reentrant push observer
controls. A completion is bound before observers can remove the new
route. Retirement commits the owning lifetime before waking a pending
caller and does not hold a navigator borrow during delivery. Regular
retirement without a value completes the result with None.
