# incular-scroll

## Architecture and support

| Contract | Status |
| --- | --- |
| Ownership | Scroll controllers, physics, metrics, extent indexing and geometry. |
| API class | application; re-exports and path overrides follow the [architecture contract](https://github.com/FabortLabs/incular/blob/master/system-design/ARCHITECTURE.md). |
| Support | Available; lifecycle and interruption contracts consolidate in G. |

Reusable, widget-independent scroll state for Incular.

The crate owns cloneable logical offset controllers, clamping physics, and
deterministic scrollbar geometry. `incular-widgets` owns `ScrollView`, lazy
viewports, and sliver descriptions, adapting them to these values without a
reverse dependency.

## Attachment-aware commands

`try_position`, `try_offset`, `try_jump_to`, and `try_animate_to`
require a live viewport. They return
`ScrollControllerError::NoAttachedPosition` before attachment and after
detachment. A controller with headless metrics still has no viewport.
The position-level methods remain available for headless use.

## Scrolling to items

`ItemScrollController` addresses a lazy list by item index instead of by
pixel. It holds the request; the viewport that lays out the list resolves it
against the rows it has just measured, through the `ScrollItemSource` of the
mounted sliver. `animate_to` covers a share of the distance that remains on
each tick, so a destination that moves while rows are measured bends the
motion and does not break it. Masonry grids use the same controller. The
existing `visible_items()` reports the range spanning visible indices;
`visible_indices()` and `on_visible_indices_changed` report the exact set
when tall tiles create holes in that range.

## Opt-in restoration

`ScrollController::restored(scope, key)` and
`ScrollController::bind_restoration(scope, key)` persist only the logical
offset through the runtime-provided restoration scope. A restored offset waits
for layout to establish content bounds, then clamps normally. If initially
loaded content is too short, the larger saved offset remains pending until the
content grows, avoiding a temporary layout overwriting the saved position.
`PageController` in `incular-widgets` is an alias of `ScrollController` and
uses the same API. Persistence is never enabled for an unbound controller.

## Variable-extent indexes

`MeasuredExtentIndex` is the measured-prefix structure used internally by
retained sliver render objects such as `SliverList`. It starts every row at a
supplied estimate, records exact extents only after a row is laid out, and
provides offset-to-index, index-to-offset, total-estimate, and viewport-range
queries without walking preceding rows. The chunked Fenwick index keeps deep
seeks bounded even for million-row data sets.

Keep an index outside rebuilt widget descriptions when data can change, then
use `set_measured_extent`, `invalidate_extent`, `insert`, `remove`, or
`move_item`. Structural changes rematerialize only the visible cache window;
post-layout measurements retain visible item identity and compensate the
viewport anchor when preceding rows change size.

## Policies and nested ownership

`ScrollPhysics` composes `Scrollability`, `BoundaryPhysics`, and `SnapPhysics`
instead of mirroring a class hierarchy. Start with `ScrollPhysics::clamping()`,
then opt into `always_scrollable`, `never_scrollable`, `bouncing`, page snap,
or fixed-extent snap. Bouncing is finite and resistant; applications advance
its `spring_step` with monotonic frame elapsed time and apply the result to a
controller, so policy code never sleeps or owns an executor.

`apply_to` composes a policy with an ancestor. An explicit clamping
receiver keeps its bounds and ballistic simulation, while a bouncing
ancestor can supply drag resistance, fling limits, momentum, and the
spring. Use `ALWAYS_SCROLLABLE` or `NEVER_SCROLLABLE` when you only mean
to override whether user input is accepted.

Use `FlingSimulation::bouncing` when the caller already owns the scroll's
explicit spring, extents, and stopping tolerance. This is the direct
counterpart to Flutter's `BouncingScrollSimulation`; ordinary scroll
views continue to obtain ballistics from `ScrollPhysics`.

`NestedScrollCoordinator` accepts controllers innermost-first. It applies a
wheel, drag, or momentum delta to one controller, then transfers only a
clamped boundary remainder to the next controller. This prevents the same
delta from moving both inner and outer viewports.
