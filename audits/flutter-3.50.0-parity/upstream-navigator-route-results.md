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

## Imperative replacement

The unchanged original registrations :1870 and :1910 have identical
names and behavior; the reference runner verified both reporter events.
A real tap pushes /A and a caller begins waiting. Replacing /A by
the live route ID immediately completes that caller with None and
mounts /B as the current route. An additional native test replaces
a lower entry by its anchor. Its completion fires while the top route,
top lifetime and active-route observer state remain untouched. The
replacement skips both transitions and the normal top-pop guard.

All 93 focused core and three mounted native checks passed. Rust's
preexisting guarded `replace` keeps its own behavior, independent of
the Flutter-style imperative `replace_route` and `replace_route_below`.

## Bulk removal from named and direct pushes

Both unchanged originals :1991 and :2042 passed. Native real touches
resolve and push the named routes /A and /B, leaving both callers
waiting. Both a registry-resolved push of /C and a direct push of /C
retire /B and /A while keeping the original / entry. Both futures become
ready without a value, and the next retained frame mounts /C.

The named registry runs route builders outside its borrow, including
builders that reenter registration. Resolving a missing name does
not change the stack or complete a pending route. All 94 native
navigation checks and four mounted tests passed.

## Pop until with a value

The unchanged original :1378 passed. Touching /B after two real pushes
returns the supplied true only to the caller of /A, the last route
popped before the original / becomes active. /B completes without a
value. A retained frame confirms that / is mounted again.

Adjacent native tests check that a typed pop preserves both the
result and route if the type is wrong or a pop guard denies it. If
the predicate itself navigates, the guarded operation cannot pop
the new top accidentally. All 96 focused core and five mounted
checks passed. The destination-local-history variant is separate.

### Destination local history

The unchanged original :1449 passed. The mounted home route adds a
local history entry before starting the two pushes. Pop-until still
delivers true to /A and no value to /B. It stops at the original home
without consuming its local entry. A subsequent ordinary back action
consumes that entry exactly once without retiring home.

Native LIFO controls also verify that two local entries are handled
before an awaited route ends, an explicitly removed entry invokes its
callback exactly once, and an internal handling step does not steal a
value meant for the final real pop. Routes with local history do not
start a route-level predictive gesture while the entry is present.
All 98 focused native navigation checks and five mounted tests passed.

## Restorable replacement

The unchanged original :1950 passed. A real touch pushes an awaited
/A. Replacing it with a route built from a registered restoration
recipe completes /A with None and mounts the new route. An extra
core control retains the replacement's ID, arguments and application
state in the saved stack, restores the same destination in a fresh
navigator, and proves that retrying with the retired ID does not run
the route builder. All 99 focused native navigation checks and five
mounted tests passed.

## Child disposal and local history

Both unchanged `widgets/routes_test.dart` originals :2017 and :2034
passed. A mounted retained child acquires its real ModalRoute and
either registers or leaves unregistered a local history entry. Replacing
only the child invokes its actual unmount hook, which removes the
entry while the route remains mounted. The registered callback fires
once; the unregistered call is a no-op. Both runs finish subsequent
frames without a layout or navigator borrow error. All six mounted
checks passed.

## Declarative page pop

The unchanged :3944 passed. Removing the top page declaratively
does not ask the imperative pop guard. It invokes the local
history callback and leaves the previous page current. Previously
Incular detached the local history without invoking the callback.

The pinned authored probe tests one and two entries. When the
transition delegate marks a page for pop, entries drain newest
first. Flutter already marks the page inactive at that frame
and continues painting its exit animation until it settles.
Native independently verifies the same callback order and route
retirement; its fixture has no animated exit. An adjacent
native test also verifies that a lower page marked for completion
does not perform those local pops. All 100 focused navigation
and seven mounted checks passed.

## Route-owned fallback results

This is authored evidence, not an original registration. The pinned
`navigator_current_result_test.dart` probe passed five cases. Flutter
reads the mounted route's current fallback on a pop or removal without
a supplied value, skips it for an explicit result, and does not read
it on local-history-only Back. A null fallback completes with null.

The native typed route can now supply the same retirement-time value.
Focused tests verify all five cases, callback invocation counts, and an
actual mounted tap that changes the value before local Back and final
removal. A native panic-isolation control confirms a faulty fallback
cannot strand its caller or postpone route retirement. All 102 core
navigation and ten mounted checks passed.

## Nearest and root context lookup

Both unchanged originals :222 and :475 passed. A real touch in a
mounted widget with no Navigator produces the missing-navigator
diagnostic during the requested rebuild. A second fixture mounts
two real nested outlets. Its first touch uses the nearest navigator:
the original root stays at y=0 and the pushed inner content stays
below y=300. The next touch looks up the root navigator, pushes a
full-window route at y=0, and leaves the inner stack unchanged.
Lookup uses retained ancestry rather than whichever route currently
has focus.

All 12 mounted Navigator and 107 route-outlet regression checks passed.

## Navigator overlay clip policy

Both unchanged duplicate-title originals :259 and :289 passed. A
native navigator defaults to a hard-edge clip and can turn it off
without replacing the mounted route. The authored pinned raster probe
adds an overflowing red overlay. At interior samples (24,45) and
(33,45), hard edge paints white then red; no clip paints red at both.
The native runtime emits retained paint with the same rectangle,
translation, and clip coverage at these positions. This check
inspects the native draw commands, not a wgpu framebuffer capture.
All 13 focused mounted tests passed.

## Typed named pushes

Pinned :576, :590, and :634 passed. Mounted named routes now verify an
erased Object-like result, a bool result that remains pending until
properly popped, and a bool result for the replacement of the entire
old stack. The two boolean waiters complete with the actual true
value. Ordinary push reveals the original route after pop; bulk push
does not bring back a route it removed. The new named bulk result is
attached to the incoming route rather than to an outgoing waiter.
Twenty-four focused native checks passed.

## Named pop and push

Pinned :695 and :737 passed. A real tap in A pops it and pushes the
named B route. The original root is retained, A's waiter completes,
and B owns a separate pending result. Both an erased Object-like
result and a deliberate no-value result pass. A later tap on B
completes only B and reveals the same root again. The Rust registry
resolves names before popping, so an unregistered name is non-destructive.
Twenty-four focused native checks passed.

## Typed named replacement

Pinned :612 and :1611 passed. The mounted incoming bool route
completes with true on pop, while replacing A with B completes
A's own String waiter without completing B's independent waiter.
A real tap on B produces the expected B result and reveals the
surviving root. A wrong outgoing result type is rejected before
the history changes. Twenty-eight focused native checks and the
two exact replacement reruns passed.

## Named route settings and arguments

Pinned :2601 and :2670 passed. A settings-aware factory receives one
request per navigation, starting with a null argument on the root.
Mounted widget lookup and direct Navigator handle tests both push A,
pop and push B, push C while keeping only the root, and replace C
with D. Each verifies the sole onscreen route, the surviving root's
identity, and the argument read from its mounted modal context.
An additional native control checks opaque argument identity in both
the generator and widget context and shows that an unresolved route
does not pop, replace, remove, or complete existing routes. All
three focused settings tests and six named result regressions passed.
