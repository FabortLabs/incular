# LayoutBuilder constraints and rebuild invalidation

Pinned Flutter 3.50.0 `ab2912035e`; unchanged Incular production `c647cb85`.

Five selected originals fully match. LayoutBuilder receives
100×200 parent limits and returns 50×100 parent and child
geometry (:10). Text in a tight zero area completes (:41).
When only MediaQuery changes, a retained non-reader does
not rebuild (:260), a whole-scope reader rebuilds once
(:289), and an inner Builder with both changed constraints
and MediaQuery still rebuilds once in the frame (:319).
See `flutter350_layoutbuilder_dependencies`.

The layout-skipped-subtree originals (:906 and :956) now pair,
using a real opaque Overlay host with a lower maintained entry.
An explicit retained LayoutBuilder update does not call its builder
while its branch has never been laid out. Once shown and then covered,
an explicit update rebuilds it with the previous actual constraints
without measuring its child. An inherited update does the same.
The test inspects the child measuring callback and actual hidden
paint, not just its recorded Widget. Both pinned originals, eight
native overlay cases and nine neighboring LayoutBuilder cases passed.
