# Reading order of unlabeled inline slots

The five exact Flutter originals in `widgets/text_test.dart:457,486,519,567,615`
passed. The matched native fixtures all failed before the fix: the parent
concatenated text from both sides of a WidgetSpan and put its semantic
child last. The new merge interleaves speech by the paragraph's own
placeholder indices, including nested paragraphs whose slot indices collide.
An ordinary zero-size, non-boundary annotation can contribute its label;
a missing label never speaks a replacement character. Empty slots still
separate spoken fragments. Explicit semantic boundaries keep an independent
child node.

The same mounted node and label survive an ancestor-only refresh. Native
controls also verify that an explicit outer merge recomputes after a mounted
child label changes, and a focus owner receives the label in source order.
Named/interactive-looking identifiers still publish separate retained
text nodes; truncated slots and empty explicit boundary geometry are not
accidentally exposed by the new merge.

All 18 focused native text layout, visibility and semantics tests passed,
including the pinned Ahem geometry checks for the separate-node path.
This does not implement TextSpan gesture recognizers.
