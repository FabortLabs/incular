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
