# Sliver list viewport clip boundaries

## Fixed and prototype extent

Pinned Flutter's fixed-extent render adaptor (`rendering/sliver_fixed_extent_list.dart`, paint-end index and `hasVisualOverflow` in `performLayout`) keeps the viewport clip when the last laid-out child reaches the paint boundary. In a 600px viewport, an empty list and three 150px rows do not request clipping; four rows at the exact edge and five rows crossing it do. This also applies when a measured prototype supplies the row extent.

The authored Flutter probe observes the actual `RenderViewport.hasVisualOverflow`. The corresponding mounted Incular probe observes whether the default hard-edge viewport clip is recorded for the same rectangle. Before the fix, Incular omitted the clip at four rows. The shared fixed-extent rule now covers fixed lists, prototype lists and PageView without changing the generic sliver extent rule. This adds authored coverage, not a new original upstream ledger match.
