# Animation sheet recording and full-scene capture

Pinned `animation/animation_sheet_test.dart:19,34,66` passed
unchanged. The locally replayed :34 and :66 goldens were
generated from the exact pinned fixtures and checked pixel-for-pixel
against actual WGPU Vulkan output. Both match.

* **Selective recording and collation:** Native animates the original
  1 px yellow square, draws the four black border strips, and
  submits a retained GPU image at each recorded 100 ms sample.
  The animation continues while capture is paused. A six-frame
  sheet with five cells per row is exactly 60×6, its local yellow
  X positions are [1,2,5,6,7,8], and its four unused cells are
  transparent. Both decoded golden PNG bytes and all native pixels
  match.
* **Outside-subtree content:** An empty recording boundary alone
  produces a fully transparent 8×2 image. A crop of the same retained
  scene root also captures the recording boundary's painted sibling.
  The resulting 40×4 sheet has yellow X positions [1,2,3,4,5,6],
  and matches all the decoded golden pixels.
* **Disposal:** Native owned capture handles survive drawing
  subsequent frames and are dropped after collation. There is no
  Flutter test binding image-disposal counter in the native case,
  so :19 remains partial; no exact backend allocation/release
  timing is asserted.

The Linux replay script runs two exact Flutter registrations and one
focused native WGPU test target. The default native test also
verifies every expected cell without a Flutter checkout.
