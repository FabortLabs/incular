# TreeSliver paint windows and row extents

Pinned Flutter: `ab2912035e160d9cad6306df307576da6128ebdb`.

All five original registrations in `rendering/sliver_tree_test.dart` ran successfully on the reference. The paired case in this change is :614, "only paints visible rows". The native test uses the same expansion state and order, 200-pixel rows, an 800×600 viewport, and scroll positions 0 and 200. The scrollable range ends at 800. A real painter records only First, Second and Third at zero. Gamma is already materialized but has not painted. It is painted on entry at offset 200, without remounting or repainting the unchanged pictures above it. A fixed-extent control also proves the viewport does not rely on an incidental clip to suppress cached drawing.

The old implementation painted all seven rows. Cache-only rows now keep their layout and semantic reach without running paint, entering the picture tree or taking hit tests. They become eligible as their interval crosses the paint window.

Two authored Flutter fixtures compare exact row positions with a 20-pixel uniform height and independently supplied heights of 30 and 10. Before the fix the native first row remained 40 pixels high even with a smaller declared extent. Fixed extents now seed the position index with their real value. The estimate no longer overrides smaller callback-supplied values. These authored fixtures do not count as original registrations.

The original basic layout is now paired with the stock-row controls below. See the animation section for the remaining partial comparisons.

Thirty focused native tests passed across tree rendering, other advanced slivers, accessibility cache, sliver opacity, and render reattachment.

## Axis diagnostics

The original at :65 rejects up, left, and right with an AxisDirection.down diagnostic. Native mounted viewports with those three directions had all laid out without a diagnostic. The check now uses the actual direction from the sliver's layout constraints, after ambient direction and reversal have resolved. The panic is debug-only, as in Flutter. All six focused native tree-sliver checks passed, including the three rejected directions and the downward controls.

## Animated segment clips

Incular clamped the first incoming row at y=0 instead of retaining its true y=-40 and had no corresponding segment clip. The fix preserves signed positions and retains one hard-edge clip per animating segment. The clip starts at the parent row's trailing edge, so sliding descendants cannot draw over their parent; it is removed once the segment settles.

The pinned authored reference and retained native display list agree on the single clip at t=0 and t=50 ms and its removal after settling. With simultaneous expansion and collapse the two clips also match at both samples, meeting at the moving second parent's trailing edge. The separate native probe explicitly checks the signed offstage position; the Flutter fixture checks the neighbouring visible positions. At this stage both original animation registrations remained partial because these authored comparisons exercise controller-driven row geometry, not all stock icons, pointer taps, collapse timing, and text paint assertions in the originals. The 8 native tree cases and 24 focused sliver clip cases passed.

## Controller changes without an animation ticker

The pinned authored controller fixture confirms that nonanimated expansion schedules one layout, places the new child at y=40, ignores a repeated expansion of the already-open node, and schedules another layout for bulk collapse. Incular previously changed the tree model but left the idle host without a frame request. The runtime now sees that a mounted viewport has a newer delegate revision even if it has no running animation and no pending widget build. The signal also survives a controller mutation during a post-frame callback. The native test verifies the unrelated runtime stays idle, and that the owner goes idle again after acknowledging the new revision. All 12 focused native cases passed, including keyed/numeric viewport center regressions. The authored fixture adds no original case credit.

## Stock rows and disclosure controls

`TreeSliver::from_nodes` supplies the Widgets library's stock presentation without depending on a design system. It reserves the same 30-pixel leading slot, 8-pixel gap and 8-pixel padding, inherits the label style, and provides a rotating 14-pixel Unicode disclosure glyph for branches. The existing custom row builder remains available.

The exact :134 case now pairs all default, no-indent, 50-pixel-indent and 100-pixel callback extent layouts. With the pinned Ahem test face and the 48-pixel, weight-900, double-underlined label style, the native label bounds agree with the original. The retained display list records both branch glyphs and the visible labels in order; the fourth root is not painted when it starts at y=600. Native pointer downs and ups toggle the branch from its leading arrow but not from the label. All three focused runtime tests passed with the pinned font loaded. This does not claim that the two complete animated originals have been paired or that GPU raster pixels were compared.

## The first stock disclosure frame starts the ticker

The delayed pinned probe waits 50 ms after expansion before pumping
the first frame. Flutter still starts at elapsed zero: beta, kappa,
and Third are at y=0, 40, and 80; a further 50 ms moves Third to y=120.
The stock native mouse-tap fixture checks Third's corresponding text
position. The baseline skipped nearly 40 px (y=127.7 rather than 88)
because it timed the animation from the input handler's wall clock.

Implicit toggles now start on the first animation frame, including
stock taps, single controller changes, and bulk changes. Explicit
timestamp APIs still start at the caller's supplied instant. The
mounted native test verifies the actual 200- and 240-pixel segment
clips, their removal when settled, and the settled stock text and
disclosure paint order. Both exact original Flutter tests, three
authored Flutter controls, and 28 focused native tests passed. The
full original animations remain partial for unpaired stock paint and
collapse details.

## Complete stock disclosure sequences

The exact original :263 and :472 sequences ran unchanged. The stock
native fixture uses real disclosure taps, the same nested branch model,
the pinned Ahem face, and the original 40-pixel rows and label style.

- **:263.** Initial beta and kappa bounds are (56, 8) and (56, 48),
  192×24 and 240×24. At 50 ms the three incoming text origins are
  y=8, 48, and 88, then settle at 88, 128, and 168. Rebuilding the stock
  widget with BounceIn keeps the same alpha element. Its outgoing
  label origins at 200 and 400 ms are −22/18/58 and −25/15/55,
  matching the reference. The branch is removed on completion and
  the no-animation tap restores the final boxes without a segment
  clip. At the first animated frame, native has already cached alpha
  at y=−32, while Flutter does not report that widget yet. Native
  omits fully clipped beta drawing rather than recording it.
- **:472.** Two stock pointer taps before the first frame collapse
  Third and expand Second together. Gamma remains exactly at
  (56, 128), 240×24, through the overlapping movement; Third moves
  from y=88 through 100 and 112 to 208. Alpha moves through −20 and
  −8 before settling at y=88, and gamma is removed. The final glyph
  runs follow the reference labels and disclosure order. The initial
  Flutter paint recorder still observes two fully clipped incoming
  paragraphs; Incular does not emit those draws and retains alpha in
  its cache.

All three native stock animation tests passed. Both originals are
paired differences for the first-frame widget materialization and
recorded paint, not failures of the verified visible geometry. No
pixel-for-pixel backend comparison is claimed.
