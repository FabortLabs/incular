# Sliver list viewport clip boundaries

## Fixed and prototype extent

Pinned Flutter's fixed-extent render adaptor (`rendering/sliver_fixed_extent_list.dart`, paint-end index and `hasVisualOverflow` in `performLayout`) keeps the viewport clip when the last laid-out child reaches the paint boundary. In a 600px viewport, an empty list and three 150px rows do not request clipping; four rows at the exact edge and five rows crossing it do. This also applies when a measured prototype supplies the row extent.

The authored Flutter probe observes the actual `RenderViewport.hasVisualOverflow`. The corresponding mounted Incular probe observes whether the default hard-edge viewport clip is recorded for the same rectangle. Before the fix, Incular omitted the clip at four rows. The shared fixed-extent rule now covers fixed lists, prototype lists and PageView without changing the generic sliver extent rule. This adds authored coverage, not a new original upstream ledger match.

## Callback-driven varied extent

Flutter's `_getChildIndexForScrollOffset` stops at the last existing child when the requested paint offset exceeds the complete extent. Therefore a nonempty varied-extent list requests the clip even when it is shorter than the viewport. The paired authored fixture checks empty, short, exact, oversized, and all-zero rows with hard-edge clipping and with clipping explicitly disabled. The native baseline missed the clip for a 550px list in a 600px viewport; it now uses the existing measured extent prefix and terminal-row status, with no additional extent callbacks or full-list scan. The focused layout extent builder and neighboring PageView suite pass. No original case was promoted from this authored test.
