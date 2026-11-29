# TreeSliver controller and bulk transitions

Pinned Flutter: `ab2912035e160d9cad6306df307576da6128ebdb`.

Seven selected `widgets/sliver_tree_test.dart` originals and their seven native equivalents passed. They exercise lookup of the same owned node, expanded state and active state separately, immediate expansion versus deferred removal after collapse, individual expansion followed by bulk collapse, individual collapse followed by bulk expansion, and the 10/0/50-pixel indentation values. The native controller fixtures mount the actual stock TreeSliver.

The two additional authored comparisons found a defect that the original final-state checks missed. Bulk expansion of active branches A and B used to snap geometry and notify nobody. It now silently expands hidden branch C under A before invoking the callbacks for B then A. Callbacks read the new branch state; C gets no direct event until it is active. With animation enabled, a real retained frame has separate animated clips and the collapsed descendants persist until settlement. Animated bulk collapse calls B, A and then C, whose row is still active as its parent begins collapsing. Repeating a settled bulk expansion now changes neither callback log nor revision.

All 17 focused native tree tests passed. The two authored Flutter callback/clip controls passed with and without motion and add no original registration credit.
