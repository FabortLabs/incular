# Accessibility title evaluation

The four TitleEvaluation originals in
`widgets/accessibility_evaluations_test.dart` passed with pinned Flutter.
The native checks locate the actual retained Title descriptor directly
and under SizedBox, Padding and Center. A similarly named semantic label
or an inherited TitleData value is not a substitute. Updating the retained
tree to remove a formerly mounted Title immediately reports its absence.

The title check inspects mounted children, not paint, dimensions, platform
sink activity or accessibility labels. A missing title attaches to the
published semantic root when Incular has one; unannotated native layouts
can legitimately have no semantic node. An actually empty widget tree
has nothing to evaluate.

Fifteen focused title, platform update and accessibility widget checks
passed, as did the headless public facade compilation.
