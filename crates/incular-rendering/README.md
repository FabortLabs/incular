# incular-rendering

## Architecture and support

| Contract | Status |
| --- | --- |
| Ownership | Renderer-neutral commands, paths, canvas and retained compositor layers. |
| API class | backend; re-exports and path overrides follow the [architecture contract](https://github.com/FabortLabs/incular/blob/master/system-design/ARCHITECTURE.md). |
| Support | Available; backend resources belong to WGPU. |

`incular-rendering` owns Incular's renderer-neutral presentation boundary:
paths, brushes, ordered display lists, canvas recording, and retained
compositor layers. It intentionally contains no window, surface, or GPU state.

Paths are retained as `kurbo::BezPath` values: Kurbo supplies tight quadratic
and cubic bounds plus winding queries, while `incular-wgpu` translates those
same elements directly to Lyon for tessellation. `incular_core::Transform`
uses Kurbo affine composition/inversion while retaining Incular's `f32`
`Offset` and `Rect` values at the public layout boundary.
`Path::from_svg` reads SVG path data, and `Path::dashed` and `Path::stroked`
derive the pieces and the area of a stroke.

Backends such as `incular-wgpu` consume these values and remain responsible for
physical DPI conversion, resource allocation, and submission. The public facade
also exposes this crate as `incular::painting` for application-facing naming.

Display lists can also carry balanced `SurfacePartitionId` markers. They are
renderer-neutral no-ops during ordinary in-view rendering, but a multi-surface
host can detach selected retained subtrees while preserving painter order and
nested partition ownership. This is the boundary used by desktop transient
surfaces: rendering owns partition identity/command separation, while native
window creation and GPU-surface policy remain outside this crate.

## Display-list and compositor contract

`incular-rendering` owns compact ordered `DisplayList` and `PaintCommand` values. It depends on
renderer-neutral core/assets types and contains no GPU state. `GlyphRun` holds
the selected font and shaped glyph positions rather than characters, so a
backend can rasterize/draw without reshaping. Render objects cache local lists;
backends must preserve command order, transforms, and rectangular clips when
lowering rectangle and glyph operations.

`PaintCommand::Image` carries an `ImageHandle`, a pixel-space source rectangle,
and a local logical destination rectangle. It follows normal painter order,
transforms, and clipping without exposing GPU resources. Use
`Canvas::draw_image`, `draw_image_rect`, or `draw_image_nine` with
`CanvasImagePaint` for source-over drawing with optional filtering.
The rectangle API crops an out-of-image source proportionally;
nine-slices keep a shared edge when the destination is smaller
than their borders. `draw_atlas` accepts typed `AtlasSprite` regions
and anchored `RSTransform` placements. `draw_raw_atlas` accepts packed
Flutter-style transform, source and ARGB arrays and validates the entire
input before recording any draw. `Canvas::save_clip_rect` can keep a
rectangle with `ClipOp::Intersect` or cut a hole with `ClipOp::Difference`.
The explicit antialias flag selects hard or fractional edges, and
`restore` recovers the previous clip. `Canvas::save_opacity_layer` isolates
source-over drawing and applies the requested opacity once on restore.
An optional local bounds rectangle crops an unfiltered group, not later draws.
`save_layer` also accepts a color filter and blend mode. Restore applies
source opacity, filtering, and then blending. When transparent source pixels
would change the output, compositing uses the full prior clip.
`save_layer_filtered(bounds, paint, ImageFilter::blur(...))` applies an
image filter to the complete group's pixels before paint alpha, color
filtering and blending. It supports the same blur, matrix, morphology,
color and composed stages as `ImageFiltered`. The outer canvas clip still
limits the result, not the blur's source support. PDF export reports a
filtered Canvas restore as unsupported rather than omitting its filter.
`Vertices` records immutable indexed triangles, strips, or fans.
`Canvas::draw_solid_vertices` paints them in input order with hard edges
and a single source-over color. For a colored mesh, add one color per
position with `Vertices::with_colors`, then call `draw_colored_vertices`
with the source opacity. Interpolation is premultiplied per vertex.
`draw_gradient_vertices` can mix linear, radial, and sweep shaders with
those colors. `draw_linear_gradient_vertices` is the linear shortcut. Add per-vertex shader coordinates with `with_texture_coordinates`;
otherwise the vertex positions are used.

`PaintCommand::ExternalTexture` draws a frame that already lives on the GPU.
Its `ExternalTexture` is an opaque producer: this crate only passes the
renderer's `ExternalTextureBackend` through and counts announced frames. The
renderer asks the producer for its pixels when it draws the command, so a new
frame needs a new recording of that picture and nothing else.

`LayerTree` stores stable generational `Picture`, `Transform`, and
`ClipRect` layers. Pictures retain `Arc<DisplayList>` payloads, transforms and
clips change independently, and flattening produces only the transient ordered
submission stream. Bounds-driven rectangular culling is conservative.

## Coordinate spaces and transform composition

Pictures contain local logical commands only. Parent-relative layout placement
and compositor-only movement are transform layers, accumulated by `flatten` to
world logical coordinates exactly once. Clip rectangles are transformed into
that same world space before culling. `flattened_pictures()` provides the local
bounds, world bounds, and active clip observed during the latest flattening for
CPU regression tests; physical DPI conversion belongs exclusively to a backend.

## Flattening only what changed

`flatten` hands out the published list again while nothing changed. When one
visible picture repaints without moving, an exclusively owned scene can
replace its reference in place, preserving placement and span offsets.
This shortcut requires ordinary unsampled transforms, hard rectangular
clips or annotations along its path; a held frame, repeated branch, slot,
linked layer or pending resource metadata keeps the ordinary walk.

For other changes it walks only the path from the root to the changed layers: a
subtree that did not change and is drawn under the same world transform and
clip is copied from the previous flatten, commands and picture placements
alike (`CompositorDiagnostics::layers_reused` counts them). Every change
marks its layer and the layer's ancestors, so a clean subtree is known
without visiting it. Effect layers also keep their subtree generation and
source bounds across flattens until something below them changes.

Scenes holding slots, leaders or followers are walked whole, since their
output depends on state outside the subtree being walked, as is content
inside a projective transform or recorded in a rotated filter's raster axes.

For lists with at least 32 cullable children ordered along an axis, the
compositor uses both increasing and decreasing bounds to find the visible
range. Relative motion between the viewport and its content determines
which neighbours enter the 64-picture prefetch list first. Each list
remembers its own direction between structural flattens. A stationary
viewport keeps the last order; a change of scale, axis or viewport extent
starts again in child order. A slot-only move reuses the recording until
the next structural flatten. Prefetch hints do not change paint order,
the scene revision or the clip. The renderer may defer their glyph work
when a visible frame needs the time.

## Retained opacity isolation

`LayerTree` also retains an `Opacity` isolation layer. It owns only a
normalized alpha value and a stable content generation; it never owns a GPU
texture or render pass. Flattening emits `PushOpacity`/`PopOpacity` around the
child stream together with conservative subtree bounds and a generation. A
backend can therefore render the child stream into a tight transparent target
and composite that result once, while an alpha-only change remains a
compositor update. A clip inside the layer is part of the cached child stream;
a clip above it remains active when the group quad is composited.

## Slots: moving and fading without recording

A transform layer that keeps moving by translation alone (a scrolled list,
a sliding panel), or an opacity layer that keeps fading strictly between 0
and 1, becomes a *slot* after its second update. The next `flatten` brackets
its content with `PushSlot`/`PopSlot`. From then on, updates change only the
`SlotTable` the scene carries (`DisplayList::slot_table`): the commands and
the scene's `SceneRevision` stay the same. A renderer can then redraw the
draws it already prepared and move or fade them through the table, instead
of lowering the scene again.

An unsampled transform's first change of linear axes (scale, rotation,
reflection or shear) promotes it immediately. A translation-only recording
is replaced once on that transition. `SlotTable::placement(slot, entry)`
returns the world-space change since recording including enclosing slots;
use `entry_at` to sample an animated offset. The existing `Translation`
marker identifies both forms of placement. Opacity slots still multiply.

Translation slots cull against their clip grown by half its extent, then
record again if they move beyond that margin. No finite fixed margin works
under arbitrary rotation and scale. General transform slots therefore keep
all materialized pictures beneath them; this never asks a lazy list for
additional rows. The outer clip still scissors draws. Reported visibility
transforms original local bounds, not the old axis-aligned world box.
Internal clip geometry and isolated texture passes are placement-dependent;
these and singular placements require fresh recording.

`LayerTree::animate_transform` and `LayerTree::animate_opacity` give a slot
an animation instead: a start, a duration and a linear or cubic curve
(`SlotTiming`). The layer takes its end value at once, and the table carries
both ends, so a renderer can evaluate every frame of it on the GPU while the
tree changes nothing. `SlotTable::entry_at` evaluates it on the CPU, and
`LayerTree::slot_animations_end` says how long frames must keep coming.

## Gaussian effects

`GaussianBlur::after_bounded_placement` projects the sigmas of a bounded
foreground or backdrop blur into target space. The sampling rectangle
keeps its local coordinates and is transformed separately by the renderer.

`GaussianBlur` and `DropShadowEffect` are renderer-neutral descriptions. Their
sigma values are logical pixels and are normalized (`< 0` and non-finite values
become zero); the backend multiplies them by the active DPI scale before
building a kernel. `LayerTree` emits `PushBlur`/`PushDropShadow` and a matching
`PopEffect`, while the source subtree's generation remains independent of its
effect parameters. This lets a compositor update sigma, shadow offset, or
shadow color without repainting the child display list. A zero-sigma blur is an
identity and does not require an isolation target.

Bounds use a finite three-sigma support: a blur expands a source by
`3 * sigma_x/y`, and a shadow unions the source with the offset, expanded source
rectangle. These are conservative logical bounds; physical target dimensions
are rounded outward by the backend. Effects do not change hit testing or
semantics geometry, and they contain no renderer or GPU resources.

Effect layers preserve command order and nesting. Clips inside an effect are
rendered into its isolated source; clips above the effect remain active when
the final result is composited. The source is therefore still an ordinary
retained display-list subtree rather than a special box-only shadow primitive.

## Color filters, blend modes, and effect chains

`ColorFilter` is a renderer-neutral 4×5 matrix over normalized straight RGBA.
`apply` uses zero RGB for transparent input, clamps/sanitizes all results, and
zeros RGB when the output alpha is zero. The GPU converts retained
premultiplied pixels to this straight representation, applies the matrix, and
premultiplies the result again. `identity`, `grayscale`, `sepia`, `brightness`,
`contrast`, `saturate`, `invert`, and `opacity` cover common adjustments.
`ColorFilter::then` composes `B(A(x))` as `B * A`, including the affine bias.

`EffectChain` is an ordered list of single-input stages. `optimized` fuses only
adjacent color matrices; blur remains a separate spatial stage, so
`color → blur → color` cannot be reordered or collapsed. Drop shadows remain a
separate multi-output layer because they emit both a shadow and the original
source. Pure color and blend stages do not expand visual bounds.

`BlendMode` defines Porter–Duff and separable artistic modes over normalized
premultiplied pixels. The public `blend_premultiplied` reference follows the
alpha-aware equation used by the GPU and is safe for zero-alpha inputs. A
blend-mode property belongs to the final composite state: it does not change
the source generation or invalidate upstream filter pixels.
