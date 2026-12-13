# Accessibility geometry behind a modal barrier

All three originals in pinned `widgets/semantics_blocked_geometry_test.dart`
passed. The mounted native checks use the real semantic graph, layout,
and scene updates. No implementation change was needed.

* :72: A page with an inline widget in its paragraph and a 100-pixel
  spacer is covered by `BlockSemantics`. Changing the paragraph from
  "a" to "bb" and the spacer to 300 moves the target down by 200 without
  changing its size. The target disappears from accessibility while
  covered. In the first exposed frame its accessibility bounds are
  exactly the new 100×20 layout box, and the node is not hidden.
* :99: A real nonopaque modal route with the same half-black barrier
  covers the application page. The host changes its bottom keyboard
  inset from 300 to 0. While the page remains blocked, its target moves
  from y=280 to y=580. On dismissing the route, the released accessibility
  node reports exactly the new layout bounds.
* :168: Removing the page while its geometry is dirty and blocked
  exposes only the replacement content, with no stale semantic nodes,
  no retained target element, and no frame error.

All ten focused native semantic geometry, merge, and blocking tests
passed.
