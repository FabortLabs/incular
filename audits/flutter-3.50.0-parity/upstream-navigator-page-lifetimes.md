# Declarative page lifetimes and pageless overlays

Five unchanged `widgets/navigator_test.dart` registrations and their
mounted Native scenes passed:

- :239 uses the result of converting a Page as an imperative route. It
  displays and pops independently of the declarative root; its result
  completes without removing a declaration.
- :1037 pops a declarative page before its push finishes. After two
  zero-time pumps it is still animating; the pop reveals the same
  retained home element and issues one declaration-removal callback.
- :1066 removes the lower page under an already visible page and
  observes the new overlay on the first frame, without replacing the
  visible element or changing its route identity.
- :3810 initializes three keyed pages, then pops and reveals the two
  original elements in order. Visibility and the external declaration
  list agree after every pop.
- :4315 verifies the complete pageless attachment sequence: two
  pageless routes over one page, a third page and its own pageless
  route, an immediate keyed reorder, and every remaining pop. Only
  popping an actual page changes the declaration list.

The focused `flutter350_navigator_interrupted_pages` target passed
all 21 tests. No production fix was required in these scenarios.

## Page-pop decisions and local history

Unchanged Flutter :979 and :3983 passed. The legacy onPopPage
decision is separate from both the mounted widget PopScope and the
declarative Page's modern outcome callback. Its veto leaves the
retained route, typed result, and removal list unchanged and emits
no pop outcome, whether called explicitly or through platform Back.
An accepted legacy decision removes the page once and preserves the
mounted-scope-before-Page ordering. A reentrant push made by the
legacy callback cannot be accidentally popped by the older attempt.

A modern PopScope veto does not create a route-local history entry.
The mounted ModalRoute exposes that the guarded page cannot be
maybe-popped and does not handle pop internally; explicitly popping
the route can still retire it.

The 24 declarative page cases, 19 mounted pop and Android Back
regressions, and focused widget Back dispatch suites passed.

## Explicit page configuration

Pinned :3881 and :3912 passed. An explicit Flutter-style page list now
uses `Navigator::set_declarative_pages`, which reports the exact
framework diagnostics for an empty list or an absent/ambiguous
onPopPage versus onDidRemovePage callback. The tests verify the
two-line debug description, ordering of the empty-list check, and
zero mutations or visible element replacement on rejection. The
low-level `set_pages` retains Incular's intentional ability to
manage an empty stack without opting into Flutter's configuration rules.

All 26 focused native page tests passed.

## Live secondary animations and pageless results

The transactional outlet tests distinguish a recovered app build error
from an aborted frame. To exercise an abort, they rethrow the matching
report through a scoped framework error handler; ordinary ErrorWidget
recovery remains unchanged. The invalid-child checks inspect the
generated-child error and its specific duplicate key instead of assuming
it escapes layout unwrapped. Failed attempts preserve the committed
focus and task state, and retry restores the original focus save. All
107 focused RouteOutlet checks passed. No new upstream credit is added.

The older outlet control for :4007 now checks actual paint and timing
instead of assuming the middle page is complete on the first frame.
Only the outgoing home and incoming top take part initially. At 30 ms
the top is at 0.3 while the middle is still dismissed and unpainted.
Once the top settles, the middle completes without its own transition
and remains covered. The unchanged original and both focused native
checks passed. This backfill adds no original registration.

Pinned cases :4007, :4141, :4442, :4555 and :4607 passed, as did the
31-test native target. The native probes capture animations from the
actual route transition builders. They verify the middle page has
no animation observation until it is allowed to mount, check forward
0.1 and reverse 0.9 samples at 30 ms, and check all chained primary,
secondary, complete and dismissed states through the keyed reversal.

Separate mounted stacks verify all four pageless result futures stay
pending until their owning page retires, under both the standard and
always-complete delegates. Removing another page preserves both the
pageless result and its element identity. No production change was
needed for these five cases.

## Debug route memory events

Pinned :943 passed (the reporter expands the type in its title to
`Route<dynamic>`). The native fixture observes the actual debug
allocation stream for a pushed route instance, not ordinary descriptor
copies. It captures one create event from the accepted push, then the
same ID's disposal after the exit overlay is gone. At 150 ms the result
has already completed, the route's widget is still mounted, and no
disposal has been reported. Holding or dropping a client Route snapshot
does not delay or duplicate disposal. A headless control disposes at pop
without waiting for a presenter.

The 33 page fixtures and eight mounted observer/accessibility regressions
passed. Allocation tracking is compiled out of release builds.

## Nonadjacent viewport switch

Pinned `navigator_test.dart:1011` passed unchanged. Its Material
`TabBarView` is only a trigger for a Navigator lifecycle regression.
A second pinned test strips away Material and uses a plain, keyed
`PageView`: temporarily swap the first two children, jump to the
neighboring slot, animate to the third slot for 300 ms with Ease,
and restore the original order. All three slots contain actual
declarative Navigators. The same native path finishes without a
tree error and leaves only the destination route mounted. The
match covers Navigator teardown and not Material widget behavior.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream \
  widgets/navigator_test.dart 'Route didAdd and dispose in same frame work'
bash audits/flutter-3.50.0-parity/run-reference-linux.sh probe \
  navigator_nonadjacent_page_lifecycle_test.dart
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_navigator_interrupted_pages \
  declarative_navigators_dispose_cleanly -- --test-threads=1
```
