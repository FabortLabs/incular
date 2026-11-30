# Declarative Navigator during in-flight page transitions

The unchanged Flutter registrations in `widgets/navigator_test.dart`
at :320, :357, :432, :4760, and :4800 passed. The native ports use a
real mounted RouteOutlet driven by a controlled clock, keyed pages,
live animations, semantic visibility, retained route identity, and
tree validation at each frame.

A batch of three pages can be removed or replaced 150 microseconds
into its incomplete top transition. The original root survives with
its route identity; the old batch fully unmounts, and only the
expected root or last replacement is visible. The 100 ms push/pop
sequence can also replace the whole history after popping an
incomplete push. A page can reenter with the same declarative key
but a new route lifetime before the previous lifetime stops exiting;
only one copy is left visible. Reapplying a root-only page list
while an exit is pending preserves the existing root and retires
the old page. All five focused cases passed without a change to
production navigation code.

## Batch visibility and zero-duration controls

Pinned :4267 shows the old home and the final new page during a
declarative multi-page push. The intermediate page is not created
yet and cannot cover the home or drive its secondary animation.
The native baseline instead showed the intermediate page immediately.
The outlet now defers the intermediate additions while their actual
top route pushes, then installs them in stack order once it completes.
After Back they are present and become visible in the correct order.

A pinned authored control, `deferred_page_visibility_boundary_test.dart`,
and the matching native control check the frame just before 300 ms,
the terminal-value frame at exactly 300 ms, and the completion a
microsecond later. At the terminal value the old page is still
visible and the intermediate one is not mounted; actual completion
occludes the home and admits the retained intermediate page offstage.

Pinned :390 and :4245 also pass: zero-duration page pops reveal the
old page in one frame and a pop observer sees the departing page and
the newly current page exactly once. Pinned :3843 repeats the same
keys while earlier exits overlap without duplicate visible routes.
Pinned :4839 updates the page history while an independently pushed
dialog pops and waits for its actual result to complete. All five
originals and seventeen focused native checks passed.

## Page pop vetoes and typed results

Pinned :6161 passed. The native ports configure the permissions and
typed callbacks on the declarative pages themselves, not a substitute
global guard. Bool and String attempts are reported once whether
vetoed or committed. A veto keeps the same page and result; an accepted
pop removes that page and reveals the previous one. The explicitly
vetoing root reports its original integer and stays mounted. It also
consumes an actual platform Back without a typed payload, although the
structural `can_pop` getter remains false. Replacing a keyed page's
policy keeps its route identity but never calls the retired callback.

The authored pinned `page_pop_callback_order_test.dart` exercises a
page veto alone, a descendant PopScope veto alone, and an accepted
guarded pop with different typed results. In each case the mounted
PopScope reports first, then the declarative Page reports the same
result. The previous native order was reversed; both vetoes now
retain the route and the accepted case reveals the root, with no
duplicated callback. This control adds no upstream registration.
