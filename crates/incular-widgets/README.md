# incular-widgets

## Architecture and support

| Contract | Status |
| --- | --- |
| Ownership | Neutral widget composition and retained build/layout/paint/input/semantics. |
| API class | application; re-exports and path overrides follow the [architecture contract](https://github.com/FabortLabs/incular/blob/master/system-design/ARCHITECTURE.md). |
| Support | Curated behavior; internal bridge is not an application API. |

Visibility preservation, offstage measurement, retained focus, and animation
muting are part of the retained widget contract and are covered by widget tests.

`FocusScope` separates three controls: `skip_traversal` omits the scope
node, `descendants_are_traversable` omits descendants from traversal only,
and `descendants_are_focusable` prevents descendant focus requests.
`with_external_focus_node` leaves these settings under the node's control.

Scope `autofocus(true)` starts at the scope node, not an arbitrary control.
An explicitly autofocusing child can take focus within the scope.
`autofocus_first_descendant(true)` opts into Incular's traversal-first
convenience instead.

`Placeholder` fills bounded axes without a child and uses its fallback
width and height only on unbounded axes. With `.child(...)`, it paints
behind that child without intercepting pointer input.

`GridPaper` paints a foreground engineering grid over its optional child.
Its line spacing and widths are retained across identical rebuilds.

`BorderRadiusGeometry::try_resolve` accepts optional text direction.
Physical corners need no direction; mixed and directional corners report
a typed error when one is missing.

`BoxDecoration::padding()` returns the border's insets, retaining any
logical start or end edges until they are resolved for text direction.

`DecoratedShapeBox` and `DecoratedBoxTransition` support both foreground
and background paint order. Painting in front does not block child input.

`Transform::flip` mirrors a child around its center. By default its hit
targets mirror along with its paint.
`Transform::scale_non_uniform` also uses that pivot, with separate axis
scales.

## Layout errors

A failed layout returns `TreeError::Layout`, whose `LayoutError` names the
widget, the application line that wrote it, the constraints it received, the
widget that removed a missing limit and a fix. `TreeError::cause` has the bare
failure to match on.

The line comes from `#[track_caller]`, in debug builds only. A `From<..> for
Widget` impl and a constructor that takes a child carry
`#[cfg_attr(debug_assertions, track_caller)]`, so release builds store nothing
and pass nothing. Without the attribute a widget is still named, but placed by
the closest widget around it. DevTools shows the same lines.

## Frame recursion diagnostics

Build, layout, paint, semantics, and compositor traversal track their active
retained paths. In debug and DevTools builds, re-entering the same node in one
phase panics early with the triggering input, constraints, widget path, last
external call, and a backtrace. All builds retain a configurable depth guard.
Reports are written to the platform crash-report directory; override it with
`INCULAR_CRASH_REPORT_DIR` and override the fallback depth with
`INCULAR_RECURSION_LIMIT`.

Legitimate deep trees use segmented stack growth at recursive traversal
boundaries, so a finite hierarchy is not mistaken for a cycle and does not
exhaust the native UI-thread stack.

This crate implements the deployable, curated subset of Flutter 3.50
`widgets.dart` vocabulary:
declarative widget descriptors, retained reconciliation, renderer-neutral
layout/composition, editing, scrolling, focus, gestures, navigation, and
semantics. Design-system components live in sibling packages. The crate root
exports only widgets whose behavior is implemented and tested; incomplete
Flutter compatibility surfaces remain internal until their contracts are
implemented. Material `ElevatedButton`/`TextField`/`TextFormField` and
`RawMaterialButton` belong to `incular-material`.

The public root is curated rather than glob-re-exported. Retained IDs, render
objects, action surfaces, lazy sliver helpers, and other implementation-only
types are available to sibling framework crates through the hidden
`incular_widgets::internal` bridge. Applications should use the root Widgets
surface or `incular::prelude::*`, never that bridge.

## Signals and Tokio replace Dart builders

`incular::reactive::Signal<T>` is the application reactive primitive. The older
core signal remains a bridge pending consolidation in Stage C. Reading a signal while an
application build runs records that dependency, so a later `set`/`update`
rebuilds the affected retained subtree. The Widgets crate deliberately does
not export Flutter's `Listenable`, `ValueListenable`, `ListenableBuilder`,
`ValueListenableBuilder`, or `StatefulBuilder` compatibility wrappers.

A `StatefulBuilder` setter runs its update synchronously. If its original
builder has unmounted, neither the closure nor the rebuild runs. In debug
builds, a mounted callback can only invalidate itself or a descendant within
its own tree; an ancestor or sibling setter still runs its closure but cannot
request a build. Use `StateSetter::try_set_state` to distinguish
`StateSetterError::Unmounted` and `StateSetterError::DuringBuild`.

Asynchronous work belongs to the runtime's Tokio task scopes. Store its
observable state in a `Signal<AsyncState<T, E>>`, start work with
`BuildContext::spawn_into`/`TaskScope`, and render the signal normally. The
Widgets crate likewise does not export `FutureBuilder`, `StreamBuilder`,
`AsyncSnapshot`, or `ConnectionState`; those Dart snapshot lifecycles are not
part of Incular's Rust API. `AsyncValue<T>` is the runtime-task alias using
`TaskFailure`; application code can use the generic `AsyncState<T, E>` when it
needs a domain-specific error type. Both provide the small
`Idle`/`Loading`/`Ready`/`Error` state model needed by ordinary applications.

`Image` uses decoded intrinsic dimensions for layout and supports explicit
width/height plus `Fill`, `Contain`, `Cover`, `None`, and `ScaleDown` fits.
It stores a shared asset handle, not bytes or GPU resources.
`Svg` shows an SVG picture from `incular-svg` as paint commands. It prepares
curves at the next half power of two above the size on screen, so that a
picture that is resized keeps its meshes most of the time.
Owns declarative built-in `Widget` descriptions and the persistent
`WidgetTree`. Elements and render objects reside in separate generational
arenas. Updating an element reconciles only its direct children: matching
prefix/suffix are reused, and a keyed lookup is created only for a changed
middle range that contains keys. Layout runs constraints down and sizes up;
paint caches are regenerated only for paint-dirty render objects.

This crate depends on core, layout, painting, and the platform-neutral
`incular-gestures` recognizers; it owns neither scheduling, native input loops,
nor GPU resources. `GestureDetector` is the retained-tree adapter, while pointer
event values and recognition state are owned by `incular-gestures`.

## Stack direction

Stack and IndexedStack accept physical or directional alignments. The stack's
optional text direction overrides its own alignment, not the direction used by
descendants. Positioned with no insets or explicit size participates in normal
Stack sizing.

## Custom desktop chrome

`WindowDragRegion` and `WindowResizeRegion` are retained hit annotations for an
undecorated native window. They own no native handle and never implement window
movement by tracking desktop coordinates. Runtime turns an unhandled primary
press into the corresponding semantic window operation, and the platform asks
the compositor/window manager to perform the real move or resize. Interactive
descendants—including buttons, editable/selectable text, gesture detectors,
raw pointer listeners, and local draggables—take precedence before the window
annotation is considered. This lets an entire title-bar row be draggable while
its controls remain ordinary widgets.

Raw desktop pointer widgets consume the same metadata-rich event shape as the
native adapter. `Listener`/`RawGestureDetector` can inspect secondary, middle,
navigation, and extra buttons plus multi-button chords. `TapRegion` remains a
primary-tap abstraction and does not reinterpret a secondary press as a tap.
`MouseRegion` uses explicit native enter/exit boundaries: an enter waits for the
first positioned move before resolving hover, and exit clears the retained
hover route exactly once. Deferred cursor values continue through ancestor raw
regions; `WindowResizeRegion` contributes the correct horizontal, vertical, or
diagonal resize cursor without changing hit testing.

## Transient presentation

`OverlayPortal` is the semantic owner for menus, context menus, combo boxes,
tooltips, and popovers. Its retained generational identity survives relayout,
and its popup child is tagged as a renderer-neutral surface partition. A desktop
backend may detach that exact retained subtree into a native popup without
building or painting a second widget tree; unsupported sessions leave it in the
same in-view overlay. Barrier content stays in the owning view and is never
mistaken for popup geometry.

Use one `OverlayPortalController` per mounted portal, even across views. A
controller can queue a show before mount; another show raises its existing
in-view popup among controlled siblings. Removing the portal releases the
controller and clears the old popup's visibility. A detached controller can
then queue a new show.

Transient geometry is view-local logical geometry. Moving/resizing the native
host therefore does not contribute to root content sizing, and paint overflow
from a popup cannot grow a `WindowSizePolicy::Content` top-level. Placement,
flip/shift/constrain policy, cross-surface dismissal, and logical accessibility
ownership are layered on top of this hosting primitive rather than being
hard-coded into individual Material menu widgets.

`TransientPlacement` and `place_transient` are the single geometry policy for
both overlay and native hosts. They resolve preferred side/alignment, RTL-aware
submenu direction, safe margins, offsets, and collision handling in the fixed
order `flip -> shift -> constrain`. The same retained result drives popup layout,
hit testing, renderer partition geometry, and the desktop host, so changing
presentation mode cannot silently move the popup to a different policy.

Dismissal is likewise semantic. A retained portal carries a role-aware
`TransientDismissPolicy`; runtime pointer/focus/Escape and parent-deactivation
events close retained chains without an invisible native barrier. Parent IDs keep
nested menus protected when a pointer or focus target is inside a descendant
popup, while unrelated sibling chains can close independently.

Native hosting never creates a second WidgetTree, focus tree, gesture arena, or
semantics tree. The transient's surface is only another presentation/input host
for the same retained subtree. Desktop events are translated from popup-local
coordinates back into the owning view before dispatch. A future OS integration
that needs a separate native accessibility root must project only the transient
semantic subtree; duplicating the owning window's full semantic tree is not a
valid implementation.

## Vector painting

`DecoratedBox`, `CustomPaint`, `Icon`, `ImageIcon`, and the decoration/value
types re-exported by this crate are the renderer-neutral painting vocabulary
from Flutter's Widgets library. Incular-specific path helpers, effect
controllers, action surfaces, and icon catalogs are implementation services;
they are available only through the hidden `incular_widgets::internal` bridge
for sibling framework crates and are not part of the application Widgets API.

`BoxDecoration::clip_path` and `hit_test` expose the outline and local hit
geometry without painting. Circles are inscribed in the shortest side.

## Host textures

`Texture` paints the frames that a `TextureRegistration` of the nearest
`TextureRegistry` scope provides: immutable CPU images through `publish`, or
GPU frames through `set_external_texture` and `mark_frame_available`. Each new
frame repaints the texture's own picture without a build or layout. A frozen
texture holds the frame shown last; a GPU frame that no renderer drew yet, or
whose device was lost, holds nothing, so the next frame replaces it.
Registrations belong to the UI thread. Producers on other threads take a
`TextureFrameNotifier` along and use it in a `UiDispatcher` callback.

## Video and audio

`VideoPlayerController`, `VideoPlayer` and `VideoProgressIndicator` follow
Flutter's `video_player`. A `MediaPlayerPlatform` makes the players: host shells
install the system's with their `media` feature, and applications their own with
`set_media_player_platform`. `AudioPlayer` plays sounds with the same ones. A controller initialized before the app runs waits
for one. The picture is a `Texture`, so frames do not build or lay out anything.

## Sliver viewport cache extents

`Viewport::scroll_cache_extent` and `CustomScrollView::scroll_cache_extent`
accept either logical pixels or a viewport multiple. The retained cache
uses the current main-axis extent for a multiple. The same cache window
sets the reach of offscreen semantics.

## Sparse tables

Use `Table::sparse(rows, columns, cells)` to lay out occupied
`(row, column, child)` entries in a fixed grid without mounting empty slots.
Unkeyed cells retain state at their coordinates; explicitly keyed cells can
retain state when moved to another coordinate. Invalid coordinates return
`SparseTableError`. For ordinary packed rows, use `Table::new` or `Table::from_rows`.

## Focused editable text

`EditableText` is the renderer-neutral Widgets primitive. Its retained editing
state is kept by the runtime and the text-domain controller; callers should
import the authoritative controller from `incular-text` (or use the facade)
rather than depending on the Widgets crate's hidden retained-tree bridge.
Material `TextField` adds themed chrome and exposes the Flutter-style
`max_lines`/`multiline` API. Selection painting is line-by-line. As in
Flutter, Left/Right move the caret in the logical order of the text, whatever
its writing direction; carets are placed with the retained Parley caret stops.
Wrap an editor in `UndoHistory` to configure its runtime undo/redo capacity.

A mounted editor can be measured through `WidgetTree::editable_intrinsic_widths`
without changing its current layout or scroll. Only the maximum reserves room
for the caret.

`WidgetTree::editable_composing_rect` reports local range bounds using
the editor’s current shaping and scroll.
Use `WidgetTree::editable_max_scroll_extent` to read the current viewport
limit without moving the selection or scrolling. For a viewport whose
position is controlled outside the editor, `EditableText::fixed_scroll_offset`
sets the horizontal position in single-line mode or the vertical position
in multiline mode. Pass `None` to restore automatic scrolling and reveal.

## Read-only selection

`SelectableRegion` is the retained selection primitive; it has no mutable text
buffer, caret, or IME route. The Material package provides `SelectableText` and
`SelectionArea` descriptors that wrap it. Their coordinator derives caret
positions and selection rectangles from the cached Parley-backed layout,
including wrapped, mixed-font, and bidirectional text; selection changes only
repaint the highlight and never reshape or rerasterize glyphs. Keep the
optional `SelectionAreaController` when application code needs the copied
selection.
Custom toolbars can call `SelectableRegion::get_selectable_button_items`
with their selection geometry, target platform, and callbacks to reuse
the mounted toolbar's action order. Pass `None::<fn()>` to omit Share.

Low-level paragraph selection commands can target one inline text fragment.
`SelectionEvent::SelectParagraph` selects the logical paragraph at the
view-space point except where a WidgetSpan separates fragments. With
`absorb: true`, it selects the addressed fragment regardless of the point.

## Opt-in editor and form restoration

Editor restoration is coordinated by the runtime restoration API. A saved
committed buffer and base/extent selection replace the application default;
IME preedit is transient composition state and is never serialized.
`Form::register_with_restoration` and `FormField::bind_restoration` apply the
same binding to a field's editor while leaving validation errors derived and
non-persistent. Stable scopes and keys come from the runtime restoration API;
ordinary controllers remain ephemeral.

`ScrollView::vertical` retains a viewport clip and content translation using a
persistent `ScrollController`; wheel changes do not rebuild, relayout, or
repaint unchanged content. Hit testing applies the same scroll/translation
coordinate changes as painting. Incular's controller-backed viewport helpers
remain internal implementation details while the public API follows Flutter's
`ScrollView`, `ListView`, `GridView`, and sliver vocabulary.

Scrollbar presentation is owned by the controls layer. Widget viewports expose
the canonical controller, metrics, notifications, and sliver protocol; they do
not silently add a scrollbar or a renderer-specific style. The retained
`SliverViewport` keeps materialized rows bounded, so a thumb jump computes its
destination offset without materializing intermediate rows. The
same viewport is used by `ListView`, `GridView`, `PageView`, and
`CustomScrollView`; applications do not need a separate lazy-list primitive.

To give independently painted rows or tiles their own retained layers,
use `ListView::add_repaint_boundaries(true)` or
`GridView::add_repaint_boundaries(true)`. Built-in lists and grids share
layers by default; custom views use their delegate's policy.

For mounted children, `Scrollable::get_offset_to_reveal` reports an
unclamped viewport offset and projected rectangle without moving the
scroll position. Use `Scrollable::ensure_visible` to apply a clamped
explicit alignment, or `Scrollable::show_on_screen` to reveal the
requested rectangle using the least movement in each enclosing viewport.

A mounted `TwoDimensionalScrollView` inherits scroll physics independently
for each position. Use `scrollable_mut().set_axis_physics(axis, Some(physics))`
to override only one axis, or pass `None` to inherit it again. An explicit
low-level viewport override takes precedence only on the same axis.
The mounted view exposes both scroll positions to assistive technology.
Use `scrollable_mut().set_exclude_from_semantics(true)` to suppress those
scroll actions without hiding cells or locking the scroll positions.

## Lazy sliver viewports

Use `SliverLayoutBuilder::reactive_sliver` for a nested render sliver driven
by signals. A dependency change requests layout without changing the viewport
or its center key. The box-builder and constraint-only APIs are unchanged.


`SliverFloatingHeader` measures its child and starts returning as soon as
scrolling reverses, including after scrolling far beyond the header.

Where slivers overlap, the viewport's `SliverPaintOrder` decides which is on
top, as Flutter's `paintOrder` does. The default `FirstIsTop` paints slivers
last to first and hit-tests them first to last, so a leading pinned or
returning header paints and receives hits above the content scrolling under
it; `CustomScrollView::paint_order(SliverPaintOrder::LastIsTop)` reverses
that.

`Scrollable::ensure_visible(tree, element, EnsureVisible)` scrolls every
viewport enclosing a mounted element, innermost first, to reveal it with
Flutter's alignment, alignment-policy, duration and curve semantics.

`SliverResizingHeader` has explicit minimum/maximum extents. Its
`scroll_behavior` accepts `SliverHeaderScrollBehavior::{Scroll, Pinned, Floating,
FloatingPinned}`; the default remains `Pinned`. All modes collapse to the minimum
extent. `Scroll` then moves it out of view, `Floating` reveals it on reversal,
and `FloatingPinned` keeps the minimum visible while re-expanding on reversal.
Pass descriptors to `CustomScrollView` to use retained resizing geometry.

`overscroll_behavior(SliverHeaderOverscrollBehavior::Stretch)` lets a leading
resizing or naturally measured header fill negative physical overlap. It
expands the child and paint extent without changing the logical scroll range,
and returns to its normal extent when overscroll ends. The default `Translate`
preserves normal sizing. Stretching requires a scroll physics policy that
permits overscroll, such as bouncing physics; it does not manufacture
overscroll under clamping physics.

`SliverNaturalHeader` measures its child like a pinned/floating header and
shares the same typed scroll/overscroll policies. Its logical extent has an
explicit validity lifecycle: an unverified `Estimate` seeds the first frame,
then an unbounded learning pass establishes the validated `Measured` extent
tied to the cross extent recorded with it — even for headers created during
overscroll, so stretched visuals are never mistaken for logical extent, and
the equal-value transition still requests another layout so presentation
constraints switch. Settled layouts stay unbounded and keep learning later
content changes (including cross-axis re-wraps with the same retained
delegate); a cross change demotes back to an estimate for revalidation, and
any genuine range change then settles through Scroll's extent policy.
Stretched (tight) samples carry no validity signal and are always ignored.
A revision-driven descendant rebuild (for example a stateful builder whose
content mutated in place) demotes back to an estimate instead, so in-place
content changes revalidate unbounded even mid-overscroll; genuine range
changes then settle through Scroll's extent policy. The same drain covers
inherited build dependencies and layout-affecting inherited render updates
at their source, while paint-only updates take no invalidation branch by
construction. Controller-driven edits join the same channel: the layout
preamble compares text content revisions (caret and selection revisions
stay visual-only), so a multiline editor that grows mid-overscroll lands
authoritatively on the next completed layout with no manual recovery.
Invalidation walks past the rebuilt element to the nearest enclosing sliver
viewport; when that viewport shrink-wraps, its size derives from content,
so the walk continues outward to enclosing measurement owners. Fixed-size
viewports report stable sizes, so inner offset changes and fixed-size
viewport activity never propagate. Only genuine content-change sources invalidate —
constraints-driven rematerializations from scrolling, stretch presentation,
or measurement passes carry no content signal, so invalidation cannot
recurse or loop. Replacing a viewport descriptor seeds
the new header from the predecessor's validated value — never validity
itself, since matching positions and types prove nothing about current
content — so equivalent replacements stay range-stable while changed content
re-establishes itself; reversal tracking moves only across identical scroll
behaviors, and stretched presentation is always recomputed live. Reversed
viewports represent leading overscroll as a negative physical offset in both
directions, so stretching applies at the reversed leading edge as well.

A shrink-wrapping viewport derives its frame size from measured content, so
when child measurement changes the authoritative extent the viewport
recomputes its constrained size and re-runs layout with consistent
constraints and metrics inside the same bounded convergence loop — one
completed layout already agrees on size, scroll range, and child geometry,
in both axes and in reverse. When viewport-dependent content keeps moving
with every new viewport extent, the bounded loop exhausts instead of
converging; the fallback then retains the last published attempt as one
consistent frame — reported size, metrics, geometry, child constraints, and
offsets from that single attempt — while the natural size stays unresolved
at the attempt's input basis rather than being recomputed from newer
content. Measurement work stays bounded at three convergence sweeps plus one
fallback positioning sweep per viewport layout. Fixed-size viewports keep
their constraint-driven size regardless of content estimates.

For custom implementations using the internal `RenderSliver` bridge,
`scroll_layout_dependency()` distinguishes cache-window reuse from geometry
that must refresh on every scroll offset. Wrappers forward that dependency.
`SliverChildLayout::placement` replaces the former `pinned` boolean with
`SliverChildPlacement::{Flow, Pinned, Floating}`: pinned and floating children
share overlay ordering, while only pinned children use viewport-edge placement.

`SingleChildScrollView`/`ScrollView` remains the eager choice for ordinary,
arbitrary child trees. `ListView.builder`, `SliverList.builder`,
`SliverFixedExtentList`, `SliverGrid`, and `SliverFillViewport` are the native
lazy vocabulary for large indexed data. Their retained `SliverViewport`
implementation builds only the visible range plus a bounded cache and never
expands `0..item_count` into Widget values.

An `ItemScrollController` scrolls these lists and grids to an item by index and
reports the items on screen. An indexed render sliver describes its rows
through `SliverItemExtents`; `ItemRenderSliver` wraps it, and the viewport
places the requested item between its measuring sweeps. The rows before the
target keep estimated extents until they scroll into view, and take their real
place without moving what is on screen.

A masonry grid (`.masonry()` on `GridView` and `SliverGrid`) keeps the place of
every tile between the first and the last one it has seen, 16 bytes each. A
jump far away starts a new run of places there, which grows upwards as well as
downwards. When it reaches the first tile, the grid is placed once more from
its real heights. The same `ItemScrollController` now seeks masonry tiles
without building the skipped prefix. `visible_indices()` reports exact
visible tiles even when the bounding `visible_items()` range contains holes.
For known extents, exact shortest-column positions require evaluating the
prefix geometry, not its widgets; distant requests advance that prefix in
bounded layout steps and land once it is known.

The fixed path computes content extent as checked/saturating
`item_count * item_extent`, then derives an exclusive range with direct
division: `floor((offset-cache)/extent)..ceil((offset+viewport+cache)/extent)`.
Only intersecting rows are mounted. A row at exactly the cache edge is omitted;
any intersecting row is retained. Existing indices in the next range keep their
Elements, RenderObjects, local pictures, text layouts and layers. Departing
indices unmount (there is deliberately no unsafe state recycling), which drops
their callbacks and reactive subscriptions through the runtime's normal
generational lifetime path.

## Lazy variable-extent slivers

Replacing a variable-extent delegate may carry old positional extents as
provisional estimates to avoid resetting unchanged content to the global
fallback. This does not establish offscreen row identity or exact totals.
Explicit extent seeds take precedence; reconciliation of reused elements and
actual child measurement establish current sizes. Confirmed sizes survive cache
eviction within that delegate. Freshly mounted rows discard unverified transfers
before measuring. Applications needing exact offscreen totals should supply
extent seeds.

Transfer visits all extent-index chunks, scans slots only in chunks with recorded
values, and performs logarithmic index lookups for those values. Diagnostics count
chunk visits, slot inspections, and candidate rows separately from lookup cost;
the transfer is not claimed to be independent of logical list length.

`SliverList` uses the same retained viewport for rows whose height is known
only after layout. It starts with an estimate, records exact extents as cached
children are laid out, and compensates the visible anchor when rows above it
change size. Offset/index lookup and range selection remain bounded, so
jumping near row 900,000 of one million items does not construct the preceding
rows. `SliverVariedExtentList` provides Flutter-shaped item extent builders
when the application has a deterministic extent function.

Use `SliverList::builder_unbounded` or an uncounted child delegate to
discover the end during layout. An omitted count does not call the
builder at construction; returning `None` ends the contiguous rows.

When a lazy source can reorder, supply
`SliverChildBuilderDelegate::find_child_index_callback` to
`SliverList::delegate`. Resolve a retained key to its new index, or return
`None` when the row was removed. The callback avoids searching or building
unrelated rows to identify a moved key.
Use `SliverList::semantic_index_offset` when an earlier sliver has
already contributed items to the same accessibility collection.

The sliver viewport owns an outer layout layer, local clip, and inner
`-scroll_offset` content transform, just like `ScrollView`. A scroll inside the
same materialized range updates only that retained transform. Crossing a cache
boundary mounts/unmounts only the changed edge rows and leaves retained rows
unchanged. Runtime diagnostics expose logical count, range, viewport/cache
sizes, and live Element/RenderObject/PictureLayer counts for debugging.

Fixed- and variable-extent materialization are implementation details behind
the public ListView/sliver surface. Semantics expose logical child counts and
materialized item indices without creating one semantic node for every logical
row.

### Back gesture observer failures

One unwinding observer panic does not stop the remaining observers.
Use `dispatch_back_gesture_checked` or `dispatch_pop_route_checked` to
collect the failed callback stage and its message instead of logging them.
Automatic nested navigators keep their existing ordinary-back priority.

## Modal barriers

Use `ModalBarrier::new()` for a transparent, input-blocking veil, optionally
with a color. Use `AnimatedModalBarrier::with_color` for a retained color
animation. A stable tap invokes the explicit `on_dismiss` handler or asks the
nearest mounted route outlet to pop. Both barriers can react to an
`EdgeInsets` notifier through `clip_details_notifier`: the accessibility
bounds change without changing layout, paint, or the pointer region.

## Application render boxes

Implement `RenderBox` to write a render object the way a Flutter
`RenderBox` subclass does. `perform_layout` lays out each child once
through `RenderBoxChildren`, positions it and returns a size inside the
constraints (anything else is a layout error). `compute_dry_layout`, the
four intrinsics and `compute_dry_baseline` measure through
`RenderBoxDryChildren` and never see the latest layout. `paint` draws a
display list behind the children, and `hit_test_self` runs after every
child missed.

A `RenderObjectWidget` creates the box once per element and updates it in
place on each rebuild. Mount it with `LeafRenderObjectWidget`,
`SingleChildRenderObjectWidget` or `MultiChildRenderObjectWidget`.
`update_render_object` returns `RenderObjectUpdate::{None, Paint, Layout}`,
so an unchanged configuration costs nothing. In debug builds,
`WidgetTree::set_debug_check_intrinsic_sizes(true)` reports a dry baseline
that disagrees with the actual one, like Flutter's `debugCheckIntrinsicSizes`.

## Retained layout closure

`LimitedBox` supplies maxima only when its incoming axis is unbounded, never
undercuts the parent minimum, and accepts no child via `LimitedBox::empty()`.
`OverflowBox` gives its child independent optional min/max constraints but
continues reporting the parent-constrained size. `Flexible`, `Expanded`, and
`Spacer` allocate proportional shares of a bounded `Row`/`Column` main axis;
the child layout records remain ordinary retained children.
`OverflowBox` and `FractionallySizedBox` resolve logical alignment from
the surrounding direction. A childless `FractionallySizedBox` still reserves
its configured fraction on bounded axes.

`Positioned` resolves edge pairs or explicit dimensions against a `Stack`.
`IndexedStack` retains and lays out every child but attaches only the selected
layer branch, hit-test branch, and semantic branch. Use
`try_signed_index` when a selection comes from a signed input; a negative
index is rejected and `None` deliberately hides every child.
`LayoutBuilder` rebuilds and reconciles one retained child only when its
incoming `Constraints` change.
`Keep::new(inputs, build)` skips its subtree while `inputs` equal those of the
previous build. `build` receives the inputs as its second argument; it should
not capture values that change. Signals and inherited values read below still
rebuild their readers.

## Coordinate spaces and transform composition

Visual render objects cache local picture commands. Each object has an outer
retained transform for its parent-derived layout offset. Scroll and translation
widgets place a second, inner transform below that placement: it holds only
`-scroll_offset` or animation displacement. This keeps normal layout, retained
picture reuse, clipping, and hit testing in the same coordinate model without
turning compositor updates into repaint work.

`Transform::new(AffineTransform::rotation(...), child)` applies a general
Kurbo-backed affine transform after layout; convenience constructors cover
translation, scale, rotation, and skew, and `.origin(...)` selects its local
pivot. `FittedBox` measures its child naturally and applies its `ImageFit` and
`Alignment` as the same retained affine layer. Pointer coordinates are mapped
through the inverse affine transform and semantics use transformed bounds.
`ScaleTransition` and `RotationTransition` are controller-driven compositor
updates, so animation keeps child layout and picture caches warm.

`Container::transform_alignment` sets its transform's pivot without
changing layout. An `AlignmentDirectional` follows the nearest
`Directionality`.

## Group opacity

`Opacity::new(0.5, child)` adds a retained isolation boundary. The child is
painted normally and the GPU compositor applies the group alpha once to the
final offscreen result, so overlapping descendants do not receive alpha
independently. Alpha is normalized to `0..=1`; non-finite values become zero.
Opacity does not imply `IgnorePointer` or hidden semantics: a transparent
button remains hit-testable and represented in the semantic tree.

`IgnorePointer` and `AbsorbPointer` make that input policy explicit without
changing painting or accessibility. Ignore removes its entire subtree from hit
testing so a painted sibling behind it can receive the pointer; absorb returns
its own retained boundary and never descends to normal child interaction.
`WidgetTree` exposes a window-local `PointerCapture` token for active gesture
streams. It is retained-safe when native OS capture is unavailable and is
released on up, cancellation, or unmount; it is never a cross-window feature.

`DragDropContext<T>` scopes typed local payloads for `Draggable<T>` and
`DragTarget<T>`. The retained arena drives start, enter, leave, update, drop,
and cancellation; `feedback()` returns an overlay-ready widget snapshot while
a drag is active. Cross-window payload transfer and lazy-list reordering are
intentionally not implied by this local contract.

For high-frequency fades, keep an `OpacityController` outside the declarative
builder and use `Opacity::controlled(controller, child)` (or
`Widget::controlled_opacity`). Controller ticks update only the retained
compositor property. Once the isolated child is warm, changing alpha does not
rebuild, relayout, repaint, rerasterize text, upload images, or retessellate
paths.

`OpacityController::fade_on_gpu(target, duration, curve, now)` goes further
for fades between two opacities strictly between 0 and 1 along a linear or
cubic curve: the next frame hands the whole fade to the compositor, and the
renderer evaluates it on the GPU. The controller does not tick, and the
scene is not touched again until the fade ends; frames only present. Other
fades run as `animate_to_curved` does.

## Gaussian blur and subtree shadows

`Blur::new(sigma, child)` and `DropShadow::new(offset, sigma, color, child)`
are retained compositor widgets. `Blur::asymmetric` and
`DropShadow::asymmetric` accept separate X/Y sigmas. Sigma is in logical
pixels, uses a finite three-sigma visual support, and is normalized at the
public boundary. The child remains the hit-test and semantic target; visual
filter expansion never enlarges its interaction bounds.

For high-frequency updates, keep a `BlurController` or
`DropShadowController` outside the declarative builder and use the corresponding
`controlled` constructor. Sigma animation recomputes only the cached GPU
filter result. Shadow offset and color changes are composite-only while the
source and sigma remain unchanged, so the isolated source and Gaussian mask
stay warm. `DropShadow` is defined from the child's isolated alpha and is drawn
behind the original subtree; it is not a rectangle inferred from widget bounds.

## Color filters, blend modes, and ordered effects

`ColorFiltered::new(ColorFilter::grayscale(1.), child)` adds a retained
straight-RGBA matrix stage. `Blend::new(BlendMode::Multiply, child)` adds a
retained final-composite mode. `Effects::new(child)` is a deliberately small
builder: calling `.color_filter(...).blur(...).opacity(...)` wraps the current
child at each step, so the call order is the execution order. It does not
flatten across a blur or shadow.

For animated matrices, keep a `ColorFilterController` outside the rebuilt
description and use `ColorFiltered::controlled`. Controller ticks update only
the compositor/filter layer (`BUILD = 0`, `LAYOUT = 0`, `PAINT = 0`); the source
picture and any unchanged upstream stage remain warm. Blend modes are discrete
and intentionally have no animation controller.

The widget tree gives each color filter and blend a stable layer ID. Updating a
matrix or blend mode changes that retained property without changing the
source generation. A downstream stage observes its input generation, so a
change before a blur invalidates that blur while a change after it does not.
Visual filter bounds do not change hit testing, focus, or semantics geometry.

## Standalone widget previews

`incular::widget_previews` (also `incular_widgets::widget_previews`) composes
widgets for a programmatic preview. `PreviewBuilder::add_wrapper` places each
new wrapper outside the existing chain. `MultiPreviewThemeData` treats its
first theme as the outermost one. The optional size, brightness, and text
scale are metadata for the embedding host; they are not global application
settings. This API does not discover preview annotations or launch a server.

Physical scroll contacts follow the nearest `ScrollConfiguration`'s
`MultitouchDragStrategy`. Contacts driving one viewport share its active
drag, so lifting one finger does not end the scroll under another.

Custom `ShapeBorder` implementations can override `lerp_from` and
`lerp_to`. `lerp_shape_border` tries both forward hooks, then the reversed
timeline. ShapeDecoration uses the resulting outline for both hit testing
and paint.


Text fields can accept a borrowed formatter through `input_formatter`.
Use a `static` formatter when multiple editors should share immutable
configuration but keep separate controllers and selections.

`DisableWidgetInspectorScope` hides implementation widgets from DevTools'
detailed child query. Nest `EnableWidgetInspectorScope` to show user content
again without affecting layout, painting, or input.

Implement `Notification` for a custom event to get a short diagnostic
description and to dispatch from a widget's optional build context.
`NotificationDispatcher` also accepts typed events that do not implement
the trait.


`RawImage` accepts `debug_image_label` and `opacity_animation`. The label is
diagnostic only; animated alpha does not replace or resize the decoded source.

Custom painters can import `CanvasTextExt` to record a styled span with `draw_text` or reuse a laid-out paragraph with `draw_text_painter`.
