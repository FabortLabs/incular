# Sliver reorderable builder key lookup

The unchanged pinned `widgets/reorderable_list_test.dart:182` passed. It mounts
7 rows, each 2,000 pixels tall with an index string key, and grows the list
to 77. Flutter does not call the finder on initial mount; growing the list
calls it for the already retained keyed row, even if it returns null.

Native `sliver_reorderable_finds_retained_builder_keys_on_rebuild_not_initial_layout`
uses the same viewport, extents, counts, and string keys. The first element
remains mounted at the same extent; the callback receives only its existing
key, and only after the update. A second native test permutes three differently
sized rows, checks that the actual elements move to their new coordinates
without remounting, and confirms that null leaves a stationary row retained
but does not preserve items moved without a mapping.

The stable identity belongs to the generated semantics row, so its subtree can
move as a unit. The original builder key is not duplicated on that wrapper.
The focused native reorderable, reorder, and page/sliver reorder suites passed.
