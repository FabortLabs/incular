# Retained semantic boundaries and geometric reading order

The unchanged pinned `widgets/semantics_refactor_regression_test.dart:9`
passed. Starting with two labeled boundaries gives two accessible nodes;
removing the inner boundary merges its label onto the outer one. The
native test keeps both widget keys, verifies the same mounted inner
element and the same outer semantic ID after update, and confirms the
retired inner semantic ID is no longer present in the published tree.
It reads the retained accessibility tree rather than simulating Flutter's
test-only finder.

The pinned `widgets/semantics_traversal_test.dart:23` dynamic
registration ran all eight named fixtures successfully. The native
counterpart mounts the same custom LayoutId geometry and explicit
semantics boundaries. It checks each leaf belongs to the ordered scope,
with the scope's LTR or RTL direction and no extra labeled group.
It exercises horizontal and vertical pairs, two-by-two grids, vertical
overlap, the A-to-M grouped layout and both directions of all eight
overlapping-pair octants. All native checks passed. The eight Flutter
expansions count as one registration site, not eight additions.
Flutter's implicit engine semantic root and allocated IDs are not compared.
