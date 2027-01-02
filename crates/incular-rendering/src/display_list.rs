use crate::backdrop::BackdropEffect;
use crate::compositor::LayerId;
use crate::effects::{
    BlendMode, BlurProfile, ColorFilter, DropShadowEffect, GaussianBlur, Morphology,
};
use crate::external_texture::ExternalTextureFrame;
use crate::geometry::{RRect, RSuperellipse, RSuperellipsePrimitive};
use crate::glyphs::GlyphRun;
use crate::gradients::Brush;
use crate::paint::{Border, FillRule, LineCap, Paint, PaintStyle, Stroke};
use crate::paths::Path;
use incular_config::Axis;
use incular_core::compact_sort::CompactSort as _;
use incular_core::{Color, IdGenerator, Matrix4, Offset, Rect, Size, Transform};
use incular_image::ImageHandle;
use std::{borrow::Cow, num::NonZeroU64, sync::Arc};

/// Flutter's `BackdropKey`: backdrop filters sharing a key in one frame
/// sample the backdrop once, as it is when the first of them is reached,
/// instead of each sampling what the filters before it drew. A backend may
/// reuse that one capture for all of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BackdropKey(NonZeroU64);

impl BackdropKey {
    /// A key no other call returns.
    #[must_use]
    pub fn new() -> Self {
        static NEXT: IdGenerator = IdGenerator::new();
        Self(NonZeroU64::new(NEXT.next()).expect("identities start at one"))
    }
}

impl Default for BackdropKey {
    fn default() -> Self {
        Self::new()
    }
}

/// How a rectangle changes the current Canvas clip.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ClipOp {
    #[default]
    Intersect,
    Difference,
}

/// Coverage and compositing policy of an active clip.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ClipCoverage {
    /// Binary inside/outside coverage.
    #[default]
    HardEdge,
    /// Applies fractional edge coverage to each enclosed operation.
    AntiAlias,
    /// Composites enclosed operations before applying edge coverage once.
    AntiAliasWithSaveLayer,
}

impl ClipCoverage {
    /// The diagnostic spelling of the corresponding Flutter Clip value.
    #[must_use]
    pub const fn flutter_name(self) -> &'static str {
        match self {
            Self::HardEdge => "Clip.hardEdge",
            Self::AntiAlias => "Clip.antiAlias",
            Self::AntiAliasWithSaveLayer => "Clip.antiAliasWithSaveLayer",
        }
    }
}

/// Retained offscreen identity for a composited rounded clip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClipIsolation {
    pub layer: LayerId,
    pub generation: u64,
}

/// Renderer-neutral identity for a detachable composition subtree.
///
/// The retained widget layer maps its generational transient-surface identity
/// onto this value. Renderers treat partition markers as no-ops unless a host
/// explicitly detaches the marked commands for presentation on another
/// surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SurfacePartitionId {
    index: u32,
    generation: u32,
}

impl SurfacePartitionId {
    #[must_use]
    pub const fn from_parts(index: u32, generation: u32) -> Self {
        Self { index, generation }
    }

    #[must_use]
    pub const fn index(self) -> u32 {
        self.index
    }

    #[must_use]
    pub const fn generation(self) -> u32 {
        self.generation
    }
}

/// Local sampling restriction for a bounded child blur.
#[derive(Clone, Debug, PartialEq)]
pub struct BlurSampleBounds {
    pub rect: Rect,
    pub stage: Arc<Transform>,
}

/// Blend modes a path applies to the target directly: the fixed-function
/// hardware blend can express them for a partly covered pixel, in one or
/// more passes. [`Canvas`] draws the other [`BlendMode`]s through a layer
/// ([`PaintCommand::PushCanvasLayer`]) around the path.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PathCoverageBlend {
    #[default]
    SourceOver,
    DestinationOut,
    DestinationIn,
    Clear,
    DestinationOver,
    Source,
    SourceIn,
    SourceAtop,
    DestinationAtop,
    Xor,
    SourceOut,
    /// Adds the covered source and clamps the sum, like Skia.
    Plus,
    Screen,
    Modulate,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PaintCommand {
    /// Begins a retained subtree that may be detached to another presentation
    /// surface. The marker itself has no visual effect.
    PushSurfacePartition {
        id: SurfacePartitionId,
    },
    /// Ends the most recent surface partition.
    PopSurfacePartition,
    /// A retained picture painted in place. Scenes that [`crate::LayerTree`]
    /// flattens share each picture's commands this way instead of copying
    /// them; walk a scene with [`expand_pictures`] to see every command.
    Picture {
        picture: PictureRef,
    },
    Rect {
        rect: Rect,
        color: Color,
    },
    /// A solid `Canvas::draw_rect` fill, which follows a convex path's
    /// scan conversion under a non-axis-aligned transform.
    CanvasRect {
        rect: Rect,
        color: Color,
    },
    /// A solid source over the current target and clip, with no local geometry.
    CanvasColor {
        color: Color,
        blend_mode: BlendMode,
    },
    /// A shader source over the active clip. The transform selects shader
    /// coordinates, not the geometry that receives the paint.
    CanvasShader {
        brush: Brush,
        filter: Option<Arc<ColorFilter>>,
        blend_mode: BlendMode,
    },
    /// A solid rectangle rasterized without fractional edge coverage.
    HardEdgeRect {
        rect: Rect,
        color: Color,
    },
    /// A solid field behind a path in an isolated clip. The local bounds
    /// enclose the clip geometry; they are not a second shape or mask.
    ClipBacking {
        bounds: Rect,
        color: Color,
    },
    RRect {
        rrect: RRect,
        brush: Brush,
    },
    Border {
        rrect: RRect,
        border: Border,
    },
    FillPath {
        path: Arc<Path>,
        brush: Brush,
        fill_rule: FillRule,
    },
    StrokePath {
        path: Arc<Path>,
        brush: Brush,
        stroke: Stroke,
    },
    /// Draws the same filled or stroked path without a fractional edge fringe.
    HardEdgePath {
        path: Arc<Path>,
        brush: Brush,
        fill_rule: FillRule,
        stroke: Option<Stroke>,
    },
    /// Applies a source filter to the sampled brush before path coverage.
    FilteredPath {
        path: Arc<Path>,
        brush: Brush,
        filter: Arc<ColorFilter>,
        fill_rule: FillRule,
        stroke: Option<Stroke>,
        blend: PathCoverageBlend,
        is_anti_alias: bool,
    },
    /// Source is image pixels; destination is local logical geometry.
    Image {
        image: ImageHandle,
        source: Rect,
        destination: Rect,
        sampling: ImageSampling,
        /// Geometric edge coverage, independent of filtering inside the draw.
        is_anti_alias: bool,
        /// Opacity of this draw, not of the composite of neighboring draws.
        opacity: f32,
    },
    /// Draws a tinted atlas sprite. The sampled image is the blend source,
    /// the constant color is its destination, and opacity applies afterward.
    TintedAtlasSprite {
        image: ImageHandle,
        source: Rect,
        destination: Rect,
        sampling: ImageSampling,
        opacity: f32,
        color: Color,
        mode: BlendMode,
    },
    /// Draws an immutable layer recording through a retained GPU raster.
    /// The backend caches its texture independently of destination geometry.
    LayerImage {
        image: Arc<crate::LayerImageScene>,
        destination: Rect,
    },
    /// Draws the whole of a frame that already lives on the GPU. The
    /// renderer asks its producer for the pixels when it draws.
    ExternalTexture {
        frame: ExternalTextureFrame,
        destination: Rect,
        sampling: ImageSampling,
    },
    GlyphRun {
        run: Arc<GlyphRun>,
        color: Color,
    },
    /// Erases the destination only where the glyph mask has coverage.
    ClearGlyphRun {
        run: Arc<GlyphRun>,
    },
    PushClip {
        rect: Rect,
    },
    /// Subtracts the rectangle from the currently admitted area.
    PushClipRectDifference {
        rect: Rect,
        is_anti_alias: bool,
    },
    PushClipRRect {
        rrect: RRect,
        coverage: ClipCoverage,
        isolation: Option<ClipIsolation>,
    },
    PushClipOval {
        rect: Rect,
        coverage: ClipCoverage,
        isolation: Option<ClipIsolation>,
        /// Transforms only the oval, not the paints inside the clip scope.
        /// None means the rectangle uses the current paint coordinates.
        clip_transform: Option<Arc<Transform>>,
    },
    PushClipPath {
        path: Arc<Path>,
        fill_rule: FillRule,
        coverage: ClipCoverage,
        /// Retained source identity for a clip masked once after isolation.
        isolation: Option<ClipIsolation>,
    },
    PopClip,
    /// Hard-edged solid mesh; triangles retain their input draw order.
    SolidVertices {
        vertices: crate::Vertices,
        color: Color,
    },
    /// A hard-edged mesh with interpolated premultiplied vertex colors.
    ColoredVertices {
        vertices: crate::Vertices,
        opacity: u8,
    },
    /// A gradient shader mixed with vertex colors within the mesh source.
    GradientVertices {
        vertices: crate::Vertices,
        shader: Brush,
        color_blend: BlendMode,
        opacity: u8,
    },
    PushTransform {
        transform: Transform,
    },
    PopTransform,
    /// Begins the content of a slot, a layer whose translation or opacity
    /// the renderer reads from [`DisplayList::slot_table`] rather than from
    /// the commands; see [`crate::SlotKind`]. Slots nest; zero is never a
    /// slot.
    PushSlot {
        slot: u32,
        kind: crate::SlotKind,
    },
    /// Ends the most recent slot.
    PopSlot,
    /// Begins an isolated Canvas layer in the current local space.
    /// Ends at PopEffect, independently of retained layer generation.
    PushCanvasLayer {
        bounds: Option<Rect>,
        paint: Arc<CanvasLayerPaint>,
    },
    /// Canvas save-layer with an image filter applied to its composite before
    /// paint alpha/color filtering/blending. Separate from the common layer
    /// command so unfiltered paint retains its size and Copy semantics.
    PushCanvasFilterLayer {
        bounds: Option<Rect>,
        paint: Arc<CanvasLayerPaint>,
        filter: Arc<crate::ImageFilter>,
    },
    /// Begins an isolated retained opacity group. The compositor renders the
    /// enclosed commands into a transparent target and applies `alpha` once
    /// when that target is composited back into its parent.
    PushOpacity {
        layer: LayerId,
        alpha: f32,
        generation: u64,
        bounds: Rect,
    },
    PopOpacity,
    /// Begins an isolated blur-filtered subtree. The generation and
    /// bounds describe source pixels only; sigma is a compositor property.
    PushBlur {
        layer: LayerId,
        blur: GaussianBlur,
        profile: BlurProfile,
        tile_mode: crate::TileMode,
        sample_bounds: Option<Arc<BlurSampleBounds>>,
        /// Local Gaussian axes for a directionally placed unbounded blur.
        /// Otherwise `blur` is already in the target's logical axes.
        placement: Option<Arc<Transform>>,
        generation: u64,
        bounds: Rect,
    },
    /// Begins a retained dilation or erosion stage over its child output.
    PushMorphology {
        layer: LayerId,
        filter: Morphology,
        /// Maps filter-local units into the isolated source's raster grid.
        stage: Arc<Transform>,
        /// None when the raster grid already shares the parent orientation.
        projection: Option<Arc<Transform>>,
        generation: u64,
        bounds: Rect,
    },
    /// Warps a complete local viewport without changing its hit geometry.
    /// Child commands use local coordinates; projection places the result
    /// in the enclosing target.
    PushViewportStretch {
        layer: LayerId,
        axis: Axis,
        strength: f32,
        projection: Arc<Transform>,
        generation: u64,
        bounds: Rect,
    },
    /// Begins an isolated arbitrary-subtree drop shadow. The child source is
    /// emitted once and the compositor draws the blurred alpha behind it.
    PushDropShadow {
        layer: LayerId,
        shadow: DropShadowEffect,
        generation: u64,
        bounds: Rect,
    },
    /// Begins an isolated straight-RGBA color-matrix stage.
    PushColorFilter {
        layer: LayerId,
        filter: Arc<ColorFilter>,
        generation: u64,
        bounds: Rect,
    },
    /// Applies a paint color filter to each enclosed image sample before
    /// geometric coverage. Non-image commands are not filtered.
    PushImageColorFilter {
        filter: Arc<ColorFilter>,
    },
    /// Multiplies each enclosed image's source alpha before its paint
    /// filter and geometric coverage. Closes with PopEffect.
    PushImageOpacity {
        alpha: f32,
    },
    /// Begins an isolated blend group. The source is emitted once and the
    /// compositor combines it with the destination in painter order.
    PushBlend {
        layer: LayerId,
        mode: BlendMode,
        generation: u64,
        bounds: Rect,
    },
    /// Begins an isolated shader-mask stage. The shader is evaluated in the
    /// mask's logical coordinate space and blended over the child source.
    PushShaderMask {
        layer: LayerId,
        shader: Arc<Brush>,
        blend_mode: BlendMode,
        mask_size: Size,
        mask_transform: Arc<Transform>,
        generation: u64,
        bounds: Rect,
    },
    /// Begins a backdrop stage. The backend samples the already painted
    /// destination in `bounds`, filters it, and then composites the filtered
    /// pixels before the child source is painted.
    PushBackdropFilter {
        layer: LayerId,
        effect: Arc<BackdropEffect>,
        blend_mode: BlendMode,
        enabled: bool,
        /// Filter-local to scene transform, if the compositor already
        /// flattened its ancestors into absolute child coordinates.
        stage: Option<Arc<Transform>>,
        /// The backdrop this stage shares with others, if any.
        backdrop_key: Option<BackdropKey>,
        generation: u64,
        bounds: Rect,
    },
    /// Begins an isolated matrix image-filter stage (Flutter's
    /// `ImageFilterLayer` with `ImageFilter.matrix`, which `Transform`
    /// uses when it has a `filterQuality`). The child source is painted
    /// untransformed into `bounds`, then resampled through `matrix`, in
    /// the stage's coordinates `stage`, with `sampling`. `filtered_bounds`
    /// covers the result.
    PushMatrixFilter {
        layer: LayerId,
        matrix: Arc<Transform>,
        /// Maps the stage's coordinates to the target's logical ones.
        stage: Arc<Transform>,
        sampling: ImageSampling,
        generation: u64,
        bounds: Rect,
        /// Shared only to keep every command small.
        filtered_bounds: Arc<Rect>,
    },
    /// Rasterizes an isolated subtree, then composites its local z=0
    /// plane with perspective-correct sampling. The projection and
    /// source bounds share the flattened commands' coordinate space.
    PushProjectiveTransform {
        layer: LayerId,
        matrix: Arc<Matrix4>,
        generation: u64,
        bounds: Rect,
        projected_bounds: Rect,
        /// Ordinary affine paint may draw without a texture when the
        /// subtree has no isolated effects to rebase. Wheel magnification
        /// requests this to preserve vector stroke coverage at its scale.
        draw_affine_direct: bool,
    },
    PopEffect,
}
/// Renderer-neutral raster filtering policy. Ordinary UI images default to
/// linear sampling; pixel art can opt into nearest-neighbour sampling.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ImageSampling {
    #[default]
    Linear,
    /// Linear interpolation confined to the source rectangle's texels.
    /// Adjacent nine-slice patches must not bleed across their shared edges.
    LinearClamped,
    /// Explicit premultiplied bilinear interpolation for direct Canvas draws.
    /// Does not inherit the backend sampler's fractional weight precision.
    LinearPrecise,
    Nearest,
    /// Linear filtering within and between mip levels when minifying.
    LinearMipmap,
    /// Mitchell-Netravali sampling of an image or isolated matrix source.
    MatrixCubic,
}
/// Paint applied once when restoring an isolated Canvas layer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CanvasLayerPaint {
    /// Source opacity before filtering the layer, rounded to eight-bit paint alpha.
    pub opacity: f32,
    /// A filter on the composited group, including transparent pixels.
    pub color_filter: Option<ColorFilter>,
    /// How the filtered source is combined with the previous canvas.
    pub blend_mode: BlendMode,
}

impl Default for CanvasLayerPaint {
    fn default() -> Self {
        Self {
            opacity: 1.,
            color_filter: None,
            blend_mode: BlendMode::SrcOver,
        }
    }
}

/// Source-over image paint for the high-level Canvas image draws.
/// Defaults match a new Flutter Paint: nearest sampling, opaque paint
/// alpha, no color filter, and an antialiased destination edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CanvasImagePaint {
    /// Texture resampling, separate from enclosing shape coverage.
    pub sampling: ImageSampling,
    /// Smooth coverage at the destination edge of a single image draw.
    /// Nine-slices use hard shared edges between their patched regions.
    pub is_anti_alias: bool,
    /// Source opacity before the optional color filter.
    pub opacity: f32,
    /// Filter evaluated on each sampled image color, not on surrounding pixels.
    pub color_filter: Option<ColorFilter>,
}

impl Default for CanvasImagePaint {
    fn default() -> Self {
        Self {
            sampling: ImageSampling::Nearest,
            is_anti_alias: true,
            opacity: 1.,
            color_filter: None,
        }
    }
}

/// Advisory raster-cache policy for one retained picture, independent
/// of the operations it draws. A picture expected to change should not
/// become a persistent raster just because it is complex.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PictureCacheHints {
    pub is_complex: bool,
    pub will_change: bool,
}

impl PictureCacheHints {
    pub const NONE: Self = Self {
        is_complex: false,
        will_change: false,
    };

    #[must_use]
    pub const fn new(is_complex: bool, will_change: bool) -> Self {
        Self {
            is_complex,
            will_change,
        }
    }

    #[must_use]
    pub const fn recommends_caching(self) -> bool {
        self.is_complex && !self.will_change
    }
}

/// A shared, immutable picture inside a flattened scene
/// ([`PaintCommand::Picture`]). Only [`crate::LayerTree`] creates these,
/// and only for pictures that hold no references themselves, so a scene
/// nests at most one level: [`expand_pictures`] never recurses further.
#[derive(Clone, Debug)]
pub struct PictureRef {
    list: Arc<DisplayList>,
    layer: crate::LayerId,
}

impl PictureRef {
    pub(crate) fn new(list: Arc<DisplayList>, layer: crate::LayerId) -> Self {
        debug_assert!(!list.has_pictures(), "picture references do not nest");
        Self { list, layer }
    }

    /// The picture layer this recording belongs to. Diagnostics use it to
    /// say which picture a draw came from.
    #[must_use]
    pub const fn layer(&self) -> crate::LayerId {
        self.layer
    }

    /// The referenced recording.
    #[must_use]
    pub fn display_list(&self) -> &DisplayList {
        &self.list
    }

    /// The referenced recording's commands.
    #[must_use]
    pub fn commands(&self) -> &[PaintCommand] {
        self.list.commands()
    }
}

impl PartialEq for PictureRef {
    /// A retained picture is recognized by identity before its commands are
    /// compared, so re-flattening an unchanged scene never walks them.
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.list, &other.list) || self.list.same_commands(&other.list)
    }
}

/// Every command `commands` paints, in order, with each
/// [`PaintCommand::Picture`] replaced by the picture's own commands. A
/// linear walk over this sees exactly what the scene looked like before
/// pictures were shared; it allocates nothing.
pub fn expand_pictures(commands: &[PaintCommand]) -> impl Iterator<Item = &PaintCommand> + Clone {
    commands.iter().flat_map(|command| {
        let (single, nested) = match command {
            PaintCommand::Picture { picture } => (None, picture.commands()),
            other => (Some(other), &[][..]),
        };
        single.into_iter().chain(nested)
    })
}

fn is_partition_push(command: &PaintCommand) -> bool {
    matches!(command, PaintCommand::PushSurfacePartition { .. })
}

/// The shared commands of one list. Most retained pictures hold a single
/// command, which needs one allocation instead of two. A flattened scene is
/// one long list that every picture is appended to, so it stays a plain `Vec`:
/// a small vector's appends are measurably slower there.
#[derive(Clone, Default)]
enum Commands {
    #[default]
    Empty,
    One(Arc<PaintCommand>),
    Many(Arc<Vec<PaintCommand>>),
}

impl Commands {
    /// A copy of `commands` in a buffer of exactly their size.
    fn exact(commands: &[PaintCommand]) -> Self {
        match commands {
            [] => Self::Empty,
            [command] => Self::One(Arc::new(command.clone())),
            _ => Self::Many(Arc::new(commands.to_vec())),
        }
    }

    fn as_slice(&self) -> &[PaintCommand] {
        match self {
            Self::Empty => &[],
            Self::One(command) => std::slice::from_ref(command),
            Self::Many(commands) => commands,
        }
    }

    /// The commands, if there is a buffer and no other list shares it.
    fn unshared_mut(&mut self) -> Option<&mut [PaintCommand]> {
        match self {
            Self::Empty => None,
            Self::One(command) => Arc::get_mut(command).map(std::slice::from_mut),
            Self::Many(commands) => Arc::get_mut(commands).map(Vec::as_mut_slice),
        }
    }

    /// The commands as a growable buffer of this list alone.
    fn make_vec(&mut self) -> &mut Vec<PaintCommand> {
        if !matches!(self, Self::Many(_)) {
            let mut commands = Vec::new();
            if let Self::One(command) = std::mem::take(self) {
                // Whoever asks is about to add another.
                commands.reserve_exact(2);
                commands.push(Arc::unwrap_or_clone(command));
            }
            *self = Self::Many(Arc::new(commands));
        }
        let Self::Many(commands) = self else {
            unreachable!("made a growable buffer above")
        };
        Arc::make_mut(commands)
    }
}

/// Recorded paint commands. Cloning is a reference-count bump; the command
/// buffer is copied only when a shared list is mutated.
#[derive(Clone, Default)]
pub struct DisplayList {
    commands: Commands,
    retired_opacity_sources: Option<Arc<Vec<LayerId>>>,
    command_flags: u8,
    picture_cache_hints: PictureCacheHints,
    /// Identity of a published scene; see [`DisplayList::revision`].
    revision: Option<SceneRevision>,
    /// Current state of the scene's slots; see [`DisplayList::slot_table`].
    slots: Option<Arc<crate::SlotTable>>,
    /// Culled pictures to prepare ahead; see [`DisplayList::prefetch_pictures`].
    prefetch: Option<Arc<[PrefetchPicture]>>,
    recording_scope_imbalance: i32,
}

/// A picture a [`crate::LayerTree`] culled because it lies just outside a
/// clip, within the margin scrolling content is built ahead (Flutter's
/// default cache extent), placed by the transform it would be drawn with.
/// It paints nothing; a renderer may prepare its resources, such as glyph
/// masks, so the frame that scrolls it into view does not have to.
#[derive(Clone, Debug)]
pub struct PrefetchPicture {
    picture: PictureRef,
    transform: Transform,
}

impl PrefetchPicture {
    pub(crate) fn new(picture: PictureRef, transform: Transform) -> Self {
        Self { picture, transform }
    }

    /// The culled recording.
    #[must_use]
    pub fn picture(&self) -> &PictureRef {
        &self.picture
    }

    /// The world transform the scene would draw the picture with.
    #[must_use]
    pub const fn transform(&self) -> Transform {
        self.transform
    }
}
/// Process-unique identity a [`crate::LayerTree`] stamps on each scene it
/// publishes. Two lists carrying the same revision record the same scene,
/// so a renderer can recognize a frame it already presented without
/// keeping the list (and its buffer) alive.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SceneRevision(std::num::NonZeroU64);
impl SceneRevision {
    pub(crate) fn next() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let value = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Self(std::num::NonZeroU64::new(value).expect("scene revisions exhausted"))
    }
}
impl PartialEq for DisplayList {
    fn eq(&self, other: &Self) -> bool {
        self.picture_cache_hints == other.picture_cache_hints
            && self.same_commands(other)
            && self.retired_opacity_sources() == other.retired_opacity_sources()
    }
}
impl PaintCommand {
    /// Equality that recognizes shared glyph runs and paths by identity
    /// before comparing their contents. Retained scenes hand the same
    /// reference-counted runs out frame after frame, so the usual
    /// comparison never walks a glyph or a path segment.
    fn same_as(&self, other: &Self) -> bool {
        fn shared<T: PartialEq>(a: &Arc<T>, b: &Arc<T>) -> bool {
            Arc::ptr_eq(a, b) || a == b
        }
        match (self, other) {
            (Self::ClearGlyphRun { run: a }, Self::ClearGlyphRun { run: b }) => {
                Arc::ptr_eq(a, b) || a == b
            }
            (Self::GlyphRun { run: a, color: ca }, Self::GlyphRun { run: b, color: cb }) => {
                ca == cb && shared(a, b)
            }
            (
                Self::FillPath {
                    path: a,
                    brush: ba,
                    fill_rule: ra,
                },
                Self::FillPath {
                    path: b,
                    brush: bb,
                    fill_rule: rb,
                },
            ) => ra == rb && ba == bb && shared(a, b),
            (
                Self::StrokePath {
                    path: a,
                    brush: ba,
                    stroke: sa,
                },
                Self::StrokePath {
                    path: b,
                    brush: bb,
                    stroke: sb,
                },
            ) => sa == sb && ba == bb && shared(a, b),
            (
                Self::HardEdgePath {
                    path: a,
                    brush: ba,
                    fill_rule: ra,
                    stroke: sa,
                },
                Self::HardEdgePath {
                    path: b,
                    brush: bb,
                    fill_rule: rb,
                    stroke: sb,
                },
            ) => ra == rb && sa == sb && ba == bb && shared(a, b),
            (
                Self::FilteredPath {
                    path: a,
                    brush: ba,
                    filter: fa,
                    fill_rule: ra,
                    stroke: sa,
                    blend: ea,
                    is_anti_alias: aa,
                },
                Self::FilteredPath {
                    path: b,
                    brush: bb,
                    filter: fb,
                    fill_rule: rb,
                    stroke: sb,
                    blend: eb,
                    is_anti_alias: ab,
                },
            ) => {
                fa == fb && ra == rb && sa == sb && ea == eb && aa == ab && ba == bb && shared(a, b)
            }
            (
                Self::PushClipPath {
                    path: a,
                    fill_rule: ra,
                    coverage: ca,
                    isolation: ia,
                },
                Self::PushClipPath {
                    path: b,
                    fill_rule: rb,
                    coverage: cb,
                    isolation: ib,
                },
            ) => ra == rb && ca == cb && ia == ib && shared(a, b),
            _ => self == other,
        }
    }
}
impl std::fmt::Debug for DisplayList {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DisplayList")
            .field("commands", &self.commands())
            .finish()
    }
}
const LAYER_IMAGE_COMMAND: u8 = 1;
const PICTURE_COMMAND: u8 = 1 << 1;
// Conservative: blanking command ranges may remove the last partition.
const PARTITION_PUSH_COMMAND: u8 = 1 << 2;
const PARTITION_INSIDE_PICTURE: u8 = 1 << 3;
// Conservative: whether the mode or clip really reads it is for the renderer.
const DESTINATION_COMMAND: u8 = 1 << 4;
const CANVAS_FILTER_COMMAND: u8 = 1 << 5;

impl DisplayList {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            commands: Commands::Empty,
            retired_opacity_sources: None,
            command_flags: 0,
            picture_cache_hints: PictureCacheHints::NONE,
            revision: None,
            slots: None,
            prefetch: None,
            recording_scope_imbalance: 0,
        }
    }

    /// The published scene this list records, when it is one: lists a
    /// [`crate::LayerTree`] flattens carry a revision that changes only when
    /// the scene does. Recording into a list (or a clone of it) clears its
    /// revision, so a list that was edited after publication never claims
    /// to be the scene it came from.
    #[must_use]
    pub const fn revision(&self) -> Option<SceneRevision> {
        self.revision
    }

    /// Publishes this list as the scene that follows `previous` on a surface:
    /// it gets a [`Self::revision`], the one of `previous` when both record
    /// the same commands, so a renderer can leave an unchanged surface alone.
    ///
    /// This is for a scene put together from the commands of others, such as
    /// a part [`Self::detach_surface_partitions`] split off. A list that
    /// already has a revision keeps it.
    #[must_use]
    pub fn published_after(mut self, previous: &Self) -> Self {
        if self.revision.is_none() {
            self.revision = previous
                .revision
                .filter(|_| self.slots.is_none() && previous.slots.is_none() && self == *previous)
                .or_else(|| Some(SceneRevision::next()));
        }
        self
    }

    pub(crate) fn set_revision(&mut self, revision: SceneRevision) {
        self.revision = Some(revision);
    }

    /// Where the slots of this scene are now. A [`crate::LayerTree`] that
    /// only moved or faded slots since it recorded the scene hands out the
    /// same commands, and the same [`Self::revision`], with a new table.
    /// `None` when the scene has no slots.
    #[must_use]
    pub fn slot_table(&self) -> Option<&crate::SlotTable> {
        self.slots.as_deref()
    }

    pub(crate) fn set_slot_table(&mut self, slots: Option<Arc<crate::SlotTable>>) {
        self.slots = slots;
    }

    /// Pictures the scene culled just outside a clip, nearest-first in
    /// paint order, that are likely to scroll into view: see
    /// [`PrefetchPicture`]. They are not part of the scene, so they never
    /// make two lists differ. Empty for lists not flattened by a
    /// [`crate::LayerTree`].
    #[must_use]
    pub fn prefetch_pictures(&self) -> &[PrefetchPicture] {
        self.prefetch.as_deref().unwrap_or_default()
    }

    pub(crate) fn set_prefetch_pictures(&mut self, pictures: Option<Arc<[PrefetchPicture]>>) {
        self.prefetch = pictures;
    }

    /// A positive count is the number of open saves closed by Canvas completion;
    /// a negative count is the number of restores ignored at the initial frame.
    /// It describes this recording, not balanced pictures replayed within it.
    #[must_use]
    pub const fn recording_scope_imbalance(&self) -> i32 {
        self.recording_scope_imbalance
    }

    /// Returns the cache advisory attached to this individual recording.
    #[must_use]
    pub const fn picture_cache_hints(&self) -> PictureCacheHints {
        self.picture_cache_hints
    }

    /// Updates the advisory without altering paint commands.
    pub fn set_picture_cache_hints(&mut self, hints: PictureCacheHints) {
        self.picture_cache_hints = hints;
        self.revision = None;
    }

    /// Layer-owned opacity sources withdrawn by this published scene.
    /// This is resource metadata, not drawing work.
    #[must_use]
    pub fn retired_opacity_sources(&self) -> &[LayerId] {
        self.retired_opacity_sources
            .as_deref()
            .map_or(&[], Vec::as_slice)
    }

    pub(crate) fn set_retired_opacity_sources(&mut self, layers: Vec<LayerId>) {
        self.retired_opacity_sources = (!layers.is_empty()).then(|| Arc::new(layers));
        self.revision = None;
    }

    /// Whether no other list shares this one's recorded commands.
    pub(crate) fn is_unshared(&mut self) -> bool {
        self.commands.unshared_mut().is_some()
    }

    /// Replaces just the references in ordinary flattened picture spans,
    /// `ranges`, with the lists `next` holds for their layers. Changes
    /// nothing and returns false unless every one can be replaced with the
    /// command count and the list's resource flags kept exact. A list some
    /// reader still holds is never changed.
    pub(crate) fn patch_pictures<'a>(
        &mut self,
        ranges: &[(std::ops::Range<usize>, crate::LayerId)],
        next: impl Fn(crate::LayerId) -> Option<&'a Arc<Self>>,
    ) -> bool {
        let Some(commands) = self.commands.unshared_mut() else {
            return false;
        };
        let replaceable = ranges.iter().all(|(range, id)| {
            matches!(
                commands.get(range.clone()),
                Some([
                    PaintCommand::PushTransform { .. },
                    PaintCommand::Picture { picture },
                    PaintCommand::PopTransform,
                ]) if picture.layer == *id && !picture.list.has_layer_images()
            ) && next(*id).is_some_and(|next| {
                !next.is_empty() && !next.has_pictures() && !next.has_layer_images()
            })
        });
        if !replaceable {
            return false;
        }
        let mut changed = false;
        for (range, id) in ranges {
            if let (PaintCommand::Picture { picture }, Some(next)) =
                (&mut commands[range.start + 1], next(*id))
                && !picture.list.same_commands(next)
            {
                *picture = PictureRef::new(next.clone(), *id);
                self.command_flags |= next.flags_as_picture();
                changed = true;
            }
        }
        if changed {
            self.revision = Some(SceneRevision::next());
        }
        true
    }

    fn commands_mut(&mut self) -> &mut Vec<PaintCommand> {
        self.revision = None;
        self.slots = None;
        self.commands.make_vec()
    }
    /// Equality of two lists whose first `matched` commands are known to be
    /// the same.
    pub(crate) fn same_scene(&self, other: &Self, matched: usize) -> bool {
        self.picture_cache_hints == other.picture_cache_hints
            && self.len() == other.len()
            && self.same_range(other, matched..self.len())
            && self.retired_opacity_sources() == other.retired_opacity_sources()
    }
    /// Whether both lists record the same commands. Lists sharing one
    /// buffer are equal without being read.
    pub(crate) fn same_commands(&self, other: &Self) -> bool {
        self.shares_buffer(other)
            || (self.len() == other.len() && self.same_range(other, 0..self.len()))
    }
    /// Whether both lists hold `range`, with the same commands in it.
    pub(crate) fn same_range(&self, other: &Self, range: std::ops::Range<usize>) -> bool {
        let (a, b) = (self.commands(), other.commands());
        match (a.get(range.clone()), b.get(range)) {
            (Some(a), Some(b)) => a.iter().zip(b).all(|(a, b)| a.same_as(b)),
            _ => false,
        }
    }
    /// Whether both lists are views of one command buffer: clones of each
    /// other that neither has recorded into since. Two empty lists share
    /// nothing and report `false`.
    #[must_use]
    pub fn shares_buffer(&self, other: &Self) -> bool {
        match (&self.commands, &other.commands) {
            (Commands::One(a), Commands::One(b)) => Arc::ptr_eq(a, b),
            (Commands::Many(a), Commands::Many(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
    /// Makes this list a copy of `other` in its own command buffer when it
    /// shares that buffer with no one and the buffer is at most twice the
    /// size `other` needs, so a picture that changes every frame stops
    /// allocating a new copy each time. An empty `other` needs no buffer,
    /// and an empty list gets one of exactly the size `other` needs.
    /// Returns `false`, leaving this list unchanged, when the buffer is
    /// shared or too large to keep.
    pub(crate) fn reuse_for_copy_of(&mut self, other: &Self) -> bool {
        let commands = other.commands();
        match &mut self.commands {
            kept if commands.is_empty() => *kept = Commands::Empty,
            kept @ Commands::Empty => *kept = Commands::exact(commands),
            Commands::One(kept) => {
                let Some(kept) = Arc::get_mut(kept) else {
                    return false;
                };
                if let [command] = commands {
                    kept.clone_from(command);
                } else {
                    self.commands = Commands::exact(commands);
                }
            }
            Commands::Many(kept) => {
                let Some(kept) = Arc::get_mut(kept) else {
                    return false;
                };
                if kept.capacity() > commands.len().saturating_mul(2) {
                    return false;
                }
                kept.clear();
                kept.extend_from_slice(commands);
            }
        }
        self.retired_opacity_sources
            .clone_from(&other.retired_opacity_sources);
        self.command_flags = other.command_flags;
        self.picture_cache_hints = other.picture_cache_hints;
        self.revision = other.revision;
        self.slots.clone_from(&other.slots);
        self.prefetch.clone_from(&other.prefetch);
        self.recording_scope_imbalance = other.recording_scope_imbalance;
        true
    }
    /// Whether nothing was ever recorded or set, as in [`Self::new`].
    pub(crate) fn is_untouched(&self) -> bool {
        let Self {
            commands,
            retired_opacity_sources,
            command_flags,
            picture_cache_hints,
            revision,
            slots,
            prefetch,
            recording_scope_imbalance,
        } = self;
        matches!(commands, Commands::Empty)
            && retired_opacity_sources.is_none()
            && *command_flags == 0
            && *picture_cache_hints == PictureCacheHints::default()
            && revision.is_none()
            && slots.is_none()
            && prefetch.is_none()
            && *recording_scope_imbalance == 0
    }
    /// A list holding the same commands in a buffer of exactly their size
    /// that it shares with no one.
    pub(crate) fn exact_copy(&self) -> Self {
        Self {
            commands: Commands::exact(self.commands()),
            retired_opacity_sources: self.retired_opacity_sources.clone(),
            command_flags: self.command_flags,
            picture_cache_hints: self.picture_cache_hints,
            revision: self.revision,
            slots: self.slots.clone(),
            prefetch: self.prefetch.clone(),
            recording_scope_imbalance: self.recording_scope_imbalance,
        }
    }
    /// Replaces the commands in `range` with markers that hold nothing,
    /// releasing what they shared, so a list kept only as a source of
    /// copies stops holding a removed layer's resources. The list is no
    /// longer a scene to draw. Returns false when `range` lies outside it.
    pub(crate) fn blank_range(&mut self, range: std::ops::Range<usize>) -> bool {
        if range.end > self.len() {
            return false;
        }
        if range.is_empty() {
            return true;
        }
        // Removing a subtree from its leaves up blanks the inner commands
        // again with every layer around them: those are only read.
        for command in &mut self.commands_mut()[range] {
            if !matches!(command, PaintCommand::PopSurfacePartition) {
                *command = PaintCommand::PopSurfacePartition;
            }
        }
        true
    }
    /// Makes room for `total` commands in one allocation, for a recording
    /// whose size is known from the previous one.
    pub(crate) fn reserve_total(&mut self, total: usize) {
        let commands = self.commands_mut();
        commands.reserve_exact(total.saturating_sub(commands.len()));
    }
    pub fn push(&mut self, command: PaintCommand) {
        self.note_command(&command);
        if matches!(self.commands, Commands::Empty) {
            self.revision = None;
            self.slots = None;
            self.commands = Commands::One(Arc::new(command));
            return;
        }
        let commands = self.commands_mut();
        if commands.len() == commands.capacity() {
            // Retained pictures usually hold one or two commands. Doubling
            // from one slot avoids Vec's four-command (576-byte) minimum.
            commands.reserve_exact(commands.len().max(1));
        }
        commands.push(command);
    }
    /// Records `picture` under `transform`, as every picture of a flattened
    /// scene is. The three commands go in together, so the shared buffer is
    /// checked for other owners once rather than for each of them.
    pub(crate) fn push_placed_picture(&mut self, transform: Transform, picture: PictureRef) {
        let picture = PaintCommand::Picture { picture };
        self.note_command(&picture);
        let commands = self.commands_mut();
        commands.reserve(3);
        // Written in place: extending from an array would build all three
        // commands on the stack first.
        commands.push(PaintCommand::PushTransform { transform });
        commands.push(picture);
        commands.push(PaintCommand::PopTransform);
    }
    pub fn extend_from(&mut self, other: &Self) {
        if other.is_empty() {
            return;
        }
        if other.slots.is_some() {
            // Slot numbers mean nothing outside the scene that owns the table.
            let mut placed = other.expanded();
            self.append_commands(&mut placed);
            return;
        }
        self.command_flags |= other.command_flags;
        self.commands_mut().extend_from_slice(other.commands());
    }

    /// This list as part of another scene, whose slot table does not know
    /// the slots of this one: they are applied where they stand now.
    pub(crate) fn into_nested(self) -> Self {
        if self.slots.is_some() {
            self.expanded()
        } else {
            self
        }
    }

    /// Appends `other`'s commands in `range`, returning false (and
    /// appending nothing) when `range` is not inside `other`.
    pub(crate) fn extend_from_range(
        &mut self,
        other: &Self,
        range: std::ops::Range<usize>,
    ) -> bool {
        let Some(commands) = other.commands().get(range) else {
            return false;
        };
        if commands.is_empty() {
            return true;
        }
        // The range holds nothing `other` did not note. A copied row of a long
        // list seldom has anything new to say, so its pictures stay unread.
        if other.command_flags & !self.command_flags != 0 {
            for command in commands {
                self.note_command(command);
            }
        }
        self.commands_mut().extend_from_slice(commands);
        true
    }

    fn note_command(&mut self, command: &PaintCommand) {
        self.command_flags |= match command {
            PaintCommand::LayerImage { image, .. } => {
                LAYER_IMAGE_COMMAND | (image.display_list().command_flags & CANVAS_FILTER_COMMAND)
            }
            PaintCommand::PushCanvasFilterLayer { paint, .. } => {
                CANVAS_FILTER_COMMAND
                    | if paint.blend_mode != BlendMode::SrcOver {
                        DESTINATION_COMMAND
                    } else {
                        0
                    }
            }
            PaintCommand::PushSurfacePartition { .. } => PARTITION_PUSH_COMMAND,
            PaintCommand::PushBlend { .. }
            | PaintCommand::CanvasColor { .. }
            | PaintCommand::CanvasShader { .. }
            | PaintCommand::PushBackdropFilter { .. } => DESTINATION_COMMAND,
            PaintCommand::PushCanvasLayer { paint, .. }
                if paint.blend_mode != BlendMode::SrcOver =>
            {
                DESTINATION_COMMAND
            }
            PaintCommand::Picture { picture } => picture.list.flags_as_picture(),
            _ => 0,
        };
    }

    /// The flags of a list that shares this one as a picture.
    const fn flags_as_picture(&self) -> u8 {
        let inside = if self.command_flags & PARTITION_PUSH_COMMAND != 0 {
            PARTITION_INSIDE_PICTURE
        } else {
            0
        };
        let carried = self.command_flags
            & (LAYER_IMAGE_COMMAND | DESTINATION_COMMAND | CANVAS_FILTER_COMMAND);
        PICTURE_COMMAND | inside | carried
    }

    /// Whether this list, or a picture it shares, holds a command that can
    /// read what is already drawn: a blend group or layer, a color or shader
    /// drawn with a blend mode, or a backdrop filter. `false` is exact, so a
    /// renderer need not look through the commands; `true` is conservative.
    #[must_use]
    pub fn may_read_destination(&self) -> bool {
        self.command_flags & DESTINATION_COMMAND != 0
    }

    /// Whether this list shares any picture ([`PaintCommand::Picture`]).
    #[must_use]
    pub fn has_pictures(&self) -> bool {
        self.command_flags & PICTURE_COMMAND != 0
    }

    /// A copy of this list with every [`PaintCommand::Picture`] replaced by
    /// the picture's commands and every slot applied, for tools and tests
    /// that inspect a flattened scene command by command.
    ///
    /// Slots are placed by their [`SlotTable`](crate::SlotTable) entries (an
    /// animation at its start): a translation slot becomes a
    /// [`PaintCommand::PushTransform`], and an opacity slot's group takes
    /// the entry's alpha. The copy has no slot table.
    #[must_use]
    pub fn expanded(&self) -> Self {
        if !self.has_pictures() && self.slots.is_none() {
            return self.clone();
        }
        let mut output = Self::new();
        let commands = expand_pictures(self.commands()).cloned();
        match self.slots.as_deref() {
            Some(table) => output.commands_mut().extend(apply_slots(commands, table)),
            None => output.commands_mut().extend(commands),
        }
        output.command_flags = self.command_flags & !(PICTURE_COMMAND | PARTITION_INSIDE_PICTURE);
        // Expansion exposes commands that were inside a picture.
        if self.command_flags & PARTITION_INSIDE_PICTURE != 0 {
            output.command_flags |= PARTITION_PUSH_COMMAND;
        }
        output.picture_cache_hints = self.picture_cache_hints;
        output
            .retired_opacity_sources
            .clone_from(&self.retired_opacity_sources);
        output
    }

    /// Whether this recording directly draws retained GPU layer images.
    #[must_use]
    pub fn has_layer_images(&self) -> bool {
        self.command_flags & LAYER_IMAGE_COMMAND != 0
    }

    /// Whether this recording, a picture, or a retained layer image may
    /// contain a filtered Canvas restore. False is exact; a previously
    /// replaced picture may leave a conservative true. Exporters which do
    /// not support the filter can skip walking ordinary recordings.
    #[must_use]
    pub fn may_contain_canvas_filter(&self) -> bool {
        self.command_flags & CANVAS_FILTER_COMMAND != 0
    }

    fn append_commands(&mut self, other: &mut Self) {
        self.command_flags |= std::mem::take(&mut other.command_flags);
        self.commands_mut().append(other.commands_mut());
    }

    /// Splits selected retained surface partitions out of this display list.
    ///
    /// Commands inside an active selected partition are omitted from `parent`
    /// and returned under that partition's stable identity. Nested selected
    /// partitions are assigned to the deepest selected surface, so a submenu
    /// can be detached independently from its owning menu. Partition markers
    /// never reach either output.
    #[must_use]
    pub fn detach_surface_partitions(
        &self,
        selected: &std::collections::HashSet<SurfacePartitionId>,
    ) -> (Self, std::collections::HashMap<SurfacePartitionId, Self>) {
        // A host splits every frame's list, and nearly every frame has no
        // popup in it: such a list is its own parent, shared rather than
        // copied command by command. The recorded flag spares it the search
        // too.
        if self.command_flags & PARTITION_PUSH_COMMAND == 0
            || !self.commands().iter().any(is_partition_push)
        {
            return (self.clone(), std::collections::HashMap::new());
        }
        let mut parent = Self::new();
        let mut detached = std::collections::HashMap::<SurfacePartitionId, Self>::new();
        let mut stack = Vec::<SurfacePartitionId>::new();
        for command in self.commands() {
            match command {
                PaintCommand::PushSurfacePartition { id } => stack.push(*id),
                PaintCommand::PopSurfacePartition => {
                    let _ = stack.pop();
                }
                command => {
                    let target = stack.iter().rev().copied().find(|id| selected.contains(id));
                    if let Some(id) = target {
                        detached.entry(id).or_default().push(command.clone());
                    } else {
                        parent.push(command.clone());
                    }
                }
            }
        }
        parent
            .retired_opacity_sources
            .clone_from(&self.retired_opacity_sources);
        // Every part keeps the slot numbers of the scene it was cut from.
        parent.slots.clone_from(&self.slots);
        for child in detached.values_mut() {
            child.slots.clone_from(&self.slots);
            child
                .retired_opacity_sources
                .clone_from(&self.retired_opacity_sources);
        }
        (parent, detached)
    }

    /// Moves every retained surface partition (an open popup, tooltip or
    /// menu) after the rest of the list, as Flutter's `Overlay` paints its
    /// entries above the routes beneath it: a popup is never covered by the
    /// widgets painted after its anchor.
    ///
    /// A lifted partition keeps the transforms that enclosed it, so it stays
    /// where it was placed, and leaves the clips and effects of its
    /// ancestors behind, so an ancestor's clip does not cut it off. Its
    /// markers are kept, so [`Self::detach_surface_partitions`] can still
    /// move it to a native surface. Nested partitions are lifted within
    /// their parent. A list without partitions is returned unchanged.
    #[must_use]
    pub fn lift_surface_partitions(self) -> Self {
        self.lift_surface_partitions_impl(None, None)
    }

    /// Lifts surface partitions and applies chronological show order among
    /// the controller-managed siblings. Unordered partitions keep their
    /// original slots, and children stay within their own parent partition.
    #[must_use]
    pub fn lift_surface_partitions_with_order(
        self,
        show_order: &std::collections::HashMap<SurfacePartitionId, u64>,
    ) -> Self {
        if show_order.len() < 2 {
            return self.lift_surface_partitions();
        }
        self.lift_surface_partitions_impl(Some(show_order), None)
    }

    /// Like chronological lifting, except marked nested partitions share
    /// their parent's stacking scope. They retain every ancestor transform
    /// but can paint earlier than the containing partition. Unmarked nested
    /// partitions, including native subsurfaces, stay in their own group.
    #[must_use]
    pub fn lift_surface_partitions_with_hoisted_order(
        self,
        show_order: &std::collections::HashMap<SurfacePartitionId, u64>,
        hoisted: &std::collections::HashSet<SurfacePartitionId>,
    ) -> Self {
        if hoisted.is_empty() {
            return self.lift_surface_partitions_with_order(show_order);
        }
        self.lift_surface_partitions_impl(Some(show_order), Some(hoisted))
    }

    fn lift_surface_partitions_impl(
        self,
        show_order: Option<&std::collections::HashMap<SurfacePartitionId, u64>>,
        hoisted: Option<&std::collections::HashSet<SurfacePartitionId>>,
    ) -> Self {
        // Ordering may outlive a popup's recorded scene or refer to another
        // surface. With nothing to lift, keep the retained command buffer.
        if self.command_flags & PARTITION_PUSH_COMMAND == 0 {
            return if show_order.is_none() {
                self
            } else {
                // Ordered lifting normally rebuilds recording metadata.
                // Preserve that behavior while reusing the untouched commands.
                Self {
                    commands: self.commands,
                    retired_opacity_sources: self.retired_opacity_sources,
                    command_flags: self.command_flags,
                    ..Self::new()
                }
            };
        }
        if show_order.is_none() && !self.commands().iter().any(is_partition_push) {
            return self;
        }
        let mut lifted = Self::lift_partitions_in(self.commands(), show_order, hoisted, None);
        lifted.retired_opacity_sources = self.retired_opacity_sources;
        lifted
    }

    fn lift_partitions_in(
        commands: &[PaintCommand],
        show_order: Option<&std::collections::HashMap<SurfacePartitionId, u64>>,
        hoisted: Option<&std::collections::HashSet<SurfacePartitionId>>,
        mut escaped: Option<&mut Vec<(Option<u64>, Self)>>,
    ) -> Self {
        let mut base = Self::new();
        let mut lifted = Self::new();
        let mut slots = Vec::new();
        let mut transforms = Vec::<Transform>::new();
        let mut index = 0;
        while index < commands.len() {
            match &commands[index] {
                PaintCommand::PushSurfacePartition { id } => {
                    // The partition runs to its matching pop.
                    let start = index;
                    let mut depth = 0usize;
                    while index < commands.len() {
                        match commands[index] {
                            PaintCommand::PushSurfacePartition { .. } => depth += 1,
                            PaintCommand::PopSurfacePartition => {
                                depth -= 1;
                                if depth == 0 {
                                    break;
                                }
                            }
                            _ => {}
                        }
                        index += 1;
                    }
                    // An unmatched partition runs to the end of the list.
                    let closed = index < commands.len();
                    let mut entry = Self::new();
                    for transform in &transforms {
                        entry.push(PaintCommand::PushTransform {
                            transform: *transform,
                        });
                    }
                    entry.push(commands[start].clone());
                    let mut nested_escapes = Vec::new();
                    entry.extend_from(&Self::lift_partitions_in(
                        &commands[start + 1..index],
                        show_order,
                        hoisted,
                        hoisted.is_some().then_some(&mut nested_escapes),
                    ));
                    if closed {
                        entry.push(PaintCommand::PopSurfacePartition);
                    }
                    for _ in &transforms {
                        entry.push(PaintCommand::PopTransform);
                    }
                    if let Some(show_order) = show_order {
                        let at = if hoisted.is_some_and(|ids| ids.contains(id)) {
                            escaped.as_deref_mut().unwrap_or(&mut slots)
                        } else {
                            &mut slots
                        };
                        at.push((show_order.get(id).copied(), entry));
                        // The recursively extracted list is still inside
                        // this partition's coordinate system. Compose the
                        // skipped transforms, without inheriting its clip.
                        at.extend(nested_escapes.into_iter().map(|(order, child)| {
                            (order, child.with_partition_transforms(&transforms))
                        }));
                    } else {
                        lifted.append_commands(&mut entry);
                    }
                }
                command => {
                    match command {
                        PaintCommand::PushTransform { transform } => transforms.push(*transform),
                        PaintCommand::PopTransform => {
                            let _ = transforms.pop();
                        }
                        _ => {}
                    }
                    base.push(command.clone());
                }
            }
            index += 1;
        }
        if !slots.is_empty() {
            let mut raised = slots
                .iter_mut()
                .filter_map(|(order, entry)| order.map(|order| (order, std::mem::take(entry))))
                .collect::<Vec<_>>();
            raised.compact_sort_by_key(|(order, _)| *order);
            let mut raised = raised.into_iter();
            for (order, mut entry) in slots {
                if order.is_some() {
                    entry = raised.next().expect("one overlay per controlled slot").1;
                }
                base.append_commands(&mut entry);
            }
        }
        if !lifted.is_empty() {
            base.append_commands(&mut lifted);
        }
        base
    }

    fn with_partition_transforms(self, transforms: &[Transform]) -> Self {
        if transforms.is_empty() {
            return self;
        }
        let mut result = Self::new();
        for transform in transforms {
            result.push(PaintCommand::PushTransform {
                transform: *transform,
            });
        }
        result.extend_from(&self);
        for _ in transforms {
            result.push(PaintCommand::PopTransform);
        }
        result
    }

    /// Wraps this list in one logical translation without mutating retained
    /// command geometry.
    ///
    /// The effect layers of a flattened scene record their bounds in scene
    /// coordinates, which this does not move. To show such a scene from
    /// another point on, move the surface's scene origin instead.
    #[must_use]
    pub fn translated(&self, offset: incular_core::Offset) -> Self {
        if self.is_empty() || offset == incular_core::Offset::ZERO {
            return self.clone();
        }
        let mut output = Self::new();
        output.push(PaintCommand::PushTransform {
            transform: Transform::translation(offset),
        });
        output.extend_from(self);
        output.recording_scope_imbalance = self.recording_scope_imbalance;
        output.push(PaintCommand::PopTransform);
        output
            .retired_opacity_sources
            .clone_from(&self.retired_opacity_sources);
        output
    }

    /// Conservatively proves that the first visual operation covers the entire
    /// `surface`, a rectangle in this list's coordinates, with an opaque
    /// axis-aligned rectangle.
    ///
    /// This is intentionally stricter than a general coverage analysis. A
    /// backend may use it before presenting through an opaque native surface;
    /// returning `false` means "not proven" and must never be interpreted as
    /// transparency being unnecessary.
    #[must_use]
    pub fn begins_with_opaque_surface_rect(&self, surface: Rect) -> bool {
        let (start, surface_size) = (surface.origin, surface.size);
        if !surface_size.width.is_finite()
            || !surface_size.height.is_finite()
            || surface_size.width <= 0.0
            || surface_size.height <= 0.0
        {
            return false;
        }
        let mut transforms = vec![Transform::IDENTITY];
        for command in expand_pictures(self.commands()) {
            match command {
                PaintCommand::PushTransform { transform } => {
                    let next = transforms
                        .last()
                        .copied()
                        .expect("root transform")
                        .then(*transform);
                    if !next.is_translation() {
                        return false;
                    }
                    transforms.push(next);
                }
                PaintCommand::PopTransform => {
                    if transforms.len() <= 1 {
                        return false;
                    }
                    transforms.pop();
                }
                PaintCommand::PushSurfacePartition { .. } | PaintCommand::PopSurfacePartition => {}
                PaintCommand::Rect { rect, color }
                | PaintCommand::CanvasRect { rect, color }
                | PaintCommand::HardEdgeRect { rect, color } => {
                    if color.alpha != u8::MAX {
                        return false;
                    }
                    let world = transforms
                        .last()
                        .expect("root transform")
                        .transform_rect_bbox(*rect);
                    const EPSILON: f32 = 0.01;
                    let left = world.origin.x - start.x;
                    let top = world.origin.y - start.y;
                    return left <= EPSILON
                        && top <= EPSILON
                        && left + world.size.width >= surface_size.width - EPSILON
                        && top + world.size.height >= surface_size.height - EPSILON;
                }
                // Any clip, effect, or visual primitive before a full opaque
                // rectangle makes complete pixel coverage impossible to prove
                // with this intentionally cheap predicate.
                _ => return false,
            }
        }
        false
    }
    #[must_use]
    pub fn commands(&self) -> &[PaintCommand] {
        self.commands.as_slice()
    }
    #[must_use]
    pub fn len(&self) -> usize {
        self.commands().len()
    }
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.commands().is_empty()
    }
    /// Removes every command, keeping a buffer for the next recording.
    pub fn clear(&mut self) {
        self.revision = None;
        self.slots = None;
        self.prefetch = None;
        self.retired_opacity_sources = None;
        self.command_flags = 0;
        self.picture_cache_hints = PictureCacheHints::NONE;
        self.recording_scope_imbalance = 0;
        if self.is_unshared() {
            // A list that is cleared is recorded into again and again, so a
            // single command makes way for a buffer that can be kept.
            self.commands.make_vec().clear();
        } else {
            self.commands = Commands::Empty;
        }
    }
}
/// A [`Canvas`] whose saves and restores do not balance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnbalancedCanvas {
    /// A restore was requested without an active save.
    RestoreWithoutSave,
    /// Recording finished with this many active saves.
    UnclosedSaves { count: usize },
}

impl std::fmt::Display for UnbalancedCanvas {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::RestoreWithoutSave => {
                f.write_str("unbalanced canvas: cannot restore at save depth 0")
            }
            Self::UnclosedSaves { count } => write!(
                f,
                "unbalanced canvas: expected save depth 0 on finish, found {count}"
            ),
        }
    }
}

impl std::error::Error for UnbalancedCanvas {}

/// How a list of points is interpreted by `Canvas::draw_points`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointMode {
    /// A mark at each point.
    Points,
    /// Independent pairs; an unmatched last point is ignored.
    Lines,
    /// A separate segment between each consecutive pair, without closing.
    Polygon,
}

#[derive(Default)]
pub struct Canvas {
    list: DisplayList,
    cull_rect: Option<Rect>,
    saves: Vec<CanvasStateEntry>,
    save_depth: usize,
}
#[derive(Clone, Copy)]
struct CanvasStateEntry {
    kind: SaveKind,
    is_save: bool,
}
#[derive(Clone, Copy)]
enum SaveKind {
    Scope,
    Transform,
    Clip,
    Layer,
}
fn decoded_image_rect(image: &ImageHandle) -> Rect {
    let decoded = image.decoded();
    Rect::from_origin_size(
        Offset::ZERO,
        Size::new(decoded.width() as f32, decoded.height() as f32),
    )
}

fn drawable_image_rect(rect: Rect) -> bool {
    rect.size.width > 0.
        && rect.size.height > 0.
        && rect.origin.x.is_finite()
        && rect.origin.y.is_finite()
        && (rect.origin.x + rect.size.width).is_finite()
        && (rect.origin.y + rect.size.height).is_finite()
}

fn canvas_paint_brush(paint: &Paint) -> Cow<'_, Brush> {
    if paint.blend_mode_value() == BlendMode::Clear {
        return Cow::Owned(Brush::Solid(Color::WHITE));
    }
    let brush = paint.brush_value();
    let (Brush::Solid(color), Some(filter)) = (brush, paint.color_filter_value()) else {
        return Cow::Borrowed(brush);
    };
    if filter.is_identity() {
        return Cow::Borrowed(brush);
    }
    // A constant brush can be filtered once before any coverage is
    // evaluated. Filtering its rendered bounds instead would tint the
    // transparent pixels outside the geometry.
    let [r, g, b, a] = filter
        .apply(crate::working_rgba(*color))
        .map(|component| (component * 255.).round() as u8);
    Cow::Owned(Brush::Solid(Color::rgba(r, g, b, a)))
}

fn canvas_shader_filter(paint: &Paint) -> Option<ColorFilter> {
    match paint.brush_value() {
        Brush::Solid(_) => None,
        _ => paint
            .color_filter_value()
            .filter(|filter| !filter.is_identity()),
    }
}

/// What a shape's paint asks for beyond a plain source-over brush.
struct CanvasPathEffect {
    /// Always set when `blend` is not source-over: only
    /// [`PaintCommand::FilteredPath`] carries a blend.
    filter: Option<Arc<ColorFilter>>,
    blend: PathCoverageBlend,
    /// The layer around a shape whose mode has no [`PathCoverageBlend`].
    layer: Option<Arc<CanvasLayerPaint>>,
}

/// The direct blend of a mode, or `None` for a mode that computes with the
/// destination color and so needs the shape in a layer of its own.
///
/// Blending a layer that holds the shape source-over is exact for those
/// modes, partly covered pixels included: with premultiplied colors, each is
/// the destination plus a term that scales with the source, so scaling the
/// source by the coverage scales the change, and a transparent source changes
/// nothing. `SrcOut` and `Modulate` do not have that property.
const fn canvas_coverage_blend(mode: BlendMode) -> Option<PathCoverageBlend> {
    Some(match mode {
        BlendMode::SrcOver => PathCoverageBlend::SourceOver,
        BlendMode::DstOut => PathCoverageBlend::DestinationOut,
        BlendMode::DstIn => PathCoverageBlend::DestinationIn,
        BlendMode::Clear => PathCoverageBlend::Clear,
        BlendMode::DstOver => PathCoverageBlend::DestinationOver,
        BlendMode::Src => PathCoverageBlend::Source,
        BlendMode::SrcIn => PathCoverageBlend::SourceIn,
        BlendMode::SrcAtop => PathCoverageBlend::SourceAtop,
        BlendMode::DstAtop => PathCoverageBlend::DestinationAtop,
        BlendMode::Xor => PathCoverageBlend::Xor,
        BlendMode::SrcOut => PathCoverageBlend::SourceOut,
        BlendMode::Plus => PathCoverageBlend::Plus,
        BlendMode::Screen => PathCoverageBlend::Screen,
        BlendMode::Modulate => PathCoverageBlend::Modulate,
        BlendMode::Multiply
        | BlendMode::Overlay
        | BlendMode::Darken
        | BlendMode::Lighten
        | BlendMode::ColorDodge
        | BlendMode::ColorBurn
        | BlendMode::HardLight
        | BlendMode::SoftLight
        | BlendMode::Difference
        | BlendMode::Exclusion
        | BlendMode::Hue
        | BlendMode::Saturation
        | BlendMode::Color
        | BlendMode::Luminosity
        // Every draw returns early for `Dst`, whose layer draws nothing too.
        | BlendMode::Dst => return None,
    })
}

fn canvas_path_effect(paint: &Paint) -> Option<CanvasPathEffect> {
    let mode = paint.blend_mode_value();
    let direct = canvas_coverage_blend(mode);
    let blend = direct.unwrap_or_default();
    let filter = match blend {
        PathCoverageBlend::Clear => Some(ColorFilter::identity()),
        PathCoverageBlend::SourceOver => canvas_shader_filter(paint),
        _ => Some(canvas_shader_filter(paint).unwrap_or_else(ColorFilter::identity)),
    };
    if direct.is_some() && filter.is_none() {
        return None;
    }
    Some(CanvasPathEffect {
        filter: filter.map(Arc::new),
        blend,
        layer: direct.is_none().then(|| {
            Arc::new(CanvasLayerPaint {
                blend_mode: mode,
                ..CanvasLayerPaint::default()
            })
        }),
    })
}

fn canvas_needs_path_effect(paint: &Paint) -> bool {
    paint.blend_mode_value() != BlendMode::SrcOver || canvas_shader_filter(paint).is_some()
}

fn sorted_canvas_rect(rect: Rect) -> Option<Rect> {
    let a = rect.origin;
    let b = a + Offset::new(rect.size.width, rect.size.height);
    if ![a.x, a.y, b.x, b.y].into_iter().all(f32::is_finite) {
        return None;
    }
    let low = Offset::new(a.x.min(b.x), a.y.min(b.y));
    Some(Rect::from_origin_size(
        low,
        Size::maybe_new((a.x - b.x).abs(), (a.y - b.y).abs())?,
    ))
}

impl Canvas {
    /// Begins a recording with a destination-space culling hint.
    /// It seeds the clip estimates without recording a physical clip.
    #[must_use]
    pub fn with_cull_rect(rect: Rect) -> Self {
        Self {
            cull_rect: Some(sorted_canvas_rect(rect).unwrap_or_default()),
            ..Self::default()
        }
    }

    fn inspected_clip(&self) -> (Rect, Transform) {
        crate::canvas_clip_bounds::inspect(
            self.list.commands(),
            self.cull_rect
                .unwrap_or(crate::canvas_clip_bounds::LARGEST_CLIP),
        )
    }

    /// Returns a conservative bound on the active clip in destination space.
    /// A nonempty result does not imply that any pixels survive a complex clip.
    #[must_use]
    pub fn destination_clip_bounds(&self) -> Rect {
        self.inspected_clip().0
    }

    /// Returns the destination clip estimate mapped back to the current
    /// local coordinate system. A singular transform has no local estimate.
    #[must_use]
    pub fn local_clip_bounds(&self) -> Rect {
        let (bounds, transform) = self.inspected_clip();
        if !crate::canvas_clip_bounds::nonempty(bounds) {
            return Rect::default();
        }
        transform
            .inverse()
            .and_then(|inverse| inverse.try_transform_rect_bbox(bounds))
            .unwrap_or_default()
    }

    /// Paints the current clip with a uniform color, ignoring the current
    /// transform. The transform still applies when establishing the clip.
    pub fn draw_color(&mut self, color: Color, blend_mode: BlendMode) {
        if blend_mode != BlendMode::Dst && (blend_mode != BlendMode::SrcOver || color.alpha != 0) {
            self.list
                .push(PaintCommand::CanvasColor { color, blend_mode });
        }
    }

    /// Fills the active clip with the paint. Stroke settings do not apply.
    /// The current transform maps the shader, without moving the clip.
    pub fn draw_paint(&mut self, paint: &Paint) {
        let blend_mode = paint.blend_mode_value();
        if blend_mode == BlendMode::Dst {
            return;
        }
        let brush = canvas_paint_brush(paint);
        if let Brush::Solid(color) = brush.as_ref() {
            self.draw_color(*color, blend_mode);
        } else {
            self.list.push(PaintCommand::CanvasShader {
                brush: brush.into_owned(),
                filter: canvas_shader_filter(paint).map(Arc::new),
                blend_mode,
            });
        }
    }

    /// Replays a picture recorded by another balanced Canvas in the
    /// current transform and clip. It shares the current destination:
    /// drawing a picture does not implicitly save an isolated layer.
    pub fn draw_picture(&mut self, picture: &DisplayList) {
        self.list.extend_from(picture);
    }

    pub fn rect(&mut self, rect: Rect, color: Color) {
        self.list.push(PaintCommand::Rect { rect, color });
    }
    pub fn rrect(&mut self, rrect: RRect, brush: impl Into<Brush>) {
        self.list.push(PaintCommand::RRect {
            rrect,
            brush: brush.into(),
        });
    }
    pub fn border(&mut self, rrect: RRect, border: Border) {
        self.list.push(PaintCommand::Border { rrect, border });
    }
    pub fn fill_path(&mut self, path: Arc<Path>, brush: impl Into<Brush>, fill_rule: FillRule) {
        self.list.push(PaintCommand::FillPath {
            path,
            brush: brush.into(),
            fill_rule,
        });
    }
    pub fn stroke_path(&mut self, path: Arc<Path>, brush: impl Into<Brush>, stroke: Stroke) {
        self.list.push(PaintCommand::StrokePath {
            path,
            brush: brush.into(),
            stroke,
        });
    }
    /// Lowers a [`Paint`] to the existing renderer-neutral path command.
    ///
    /// Color filtering happens before geometric coverage. Every blend mode
    /// affects only the path's covered pixels, in proportion to their
    /// coverage. The modes that compute with the destination color, from
    /// `Multiply` to `Luminosity` but not `Screen` and `Modulate`, record the
    /// path in a layer of its own, which costs an offscreen pass per shape:
    /// to blend many shapes at once, draw them inside one [`Self::save_layer`]
    /// with that mode.
    pub fn draw_path(&mut self, path: Arc<Path>, paint: &Paint, fill_rule: FillRule) {
        if paint.blend_mode_value() == BlendMode::Dst {
            return;
        }

        self.record_painted_path(
            path,
            canvas_paint_brush(paint).into_owned(),
            fill_rule,
            (paint.style_value() == PaintStyle::Stroke).then(|| paint.stroke_value()),
            canvas_path_effect(paint).as_ref(),
            paint.is_anti_alias(),
        );
    }

    fn record_painted_path(
        &mut self,
        path: Arc<Path>,
        brush: Brush,
        fill_rule: FillRule,
        stroke: Option<Stroke>,
        effect: Option<&CanvasPathEffect>,
        is_anti_alias: bool,
    ) {
        let layer = effect.and_then(|effect| effect.layer.as_ref());
        if let Some(paint) = layer {
            // The renderer bounds the layer to the shape: only it knows how
            // far a hairline or an antialiased edge reaches in device pixels.
            self.list.push(PaintCommand::PushCanvasLayer {
                bounds: None,
                paint: Arc::clone(paint),
            });
        }
        if let Some((filter, blend)) =
            effect.and_then(|effect| Some((effect.filter.as_ref()?, effect.blend)))
        {
            self.list.push(PaintCommand::FilteredPath {
                path,
                brush,
                filter: Arc::clone(filter),
                fill_rule,
                stroke,
                blend,
                is_anti_alias,
            });
        } else if !is_anti_alias {
            self.list.push(PaintCommand::HardEdgePath {
                path,
                brush,
                fill_rule,
                stroke,
            });
        } else if let Some(stroke) = stroke {
            self.stroke_path(path, brush, stroke);
        } else {
            self.fill_path(path, brush, fill_rule);
        }
        if layer.is_some() {
            self.list.push(PaintCommand::PopEffect);
        }
    }

    /// Draws one segment. A line always uses the paint's stroke settings,
    /// regardless of its shape style.
    pub fn draw_line(&mut self, start: Offset, end: Offset, paint: &Paint) {
        if paint.blend_mode_value() == BlendMode::Dst {
            return;
        }

        let filter = canvas_path_effect(paint);
        self.draw_segment(
            start,
            end,
            &canvas_paint_brush(paint),
            paint.stroke_value(),
            filter.as_ref(),
            paint.is_anti_alias(),
        );
    }

    /// Draws point marks or independent segments. In point mode, both
    /// butt and square caps make square marks, as do zero-width strokes.
    pub fn draw_points(&mut self, mode: PointMode, points: &[Offset], paint: &Paint) {
        if paint.blend_mode_value() == BlendMode::Dst {
            return;
        }

        let brush = canvas_paint_brush(paint);
        let filter = canvas_path_effect(paint);
        let is_anti_alias = paint.is_anti_alias();
        let mut stroke = paint.stroke_value();
        match mode {
            PointMode::Points => {
                if stroke.width == 0. || stroke.cap == LineCap::Butt {
                    stroke.cap = LineCap::Square;
                }
                for &at in points {
                    self.record_segment(at, at, &brush, stroke, filter.as_ref(), is_anti_alias);
                }
            }
            PointMode::Lines => {
                for pair in points.as_chunks::<2>().0 {
                    self.draw_segment(
                        pair[0],
                        pair[1],
                        &brush,
                        stroke,
                        filter.as_ref(),
                        is_anti_alias,
                    );
                }
            }
            PointMode::Polygon => {
                for pair in points.windows(2) {
                    self.draw_segment(
                        pair[0],
                        pair[1],
                        &brush,
                        stroke,
                        filter.as_ref(),
                        is_anti_alias,
                    );
                }
            }
        }
    }

    fn draw_segment(
        &mut self,
        start: Offset,
        end: Offset,
        brush: &Brush,
        mut stroke: Stroke,
        effect: Option<&CanvasPathEffect>,
        is_anti_alias: bool,
    ) {
        // Hairline line and polygon modes use butt behavior, unlike hairline stamps.
        if stroke.width == 0. {
            stroke.cap = LineCap::Butt;
        }
        self.record_segment(start, end, brush, stroke, effect, is_anti_alias);
    }

    fn record_segment(
        &mut self,
        start: Offset,
        end: Offset,
        brush: &Brush,
        stroke: Stroke,
        effect: Option<&CanvasPathEffect>,
        is_anti_alias: bool,
    ) {
        if start == end && stroke.cap == LineCap::Butt
            || ![start.x, start.y, end.x, end.y]
                .into_iter()
                .all(f32::is_finite)
        {
            return;
        }
        let mut path = Path::builder();
        path.move_to(start).line_to(end);
        self.record_painted_path(
            Arc::new(path.build()),
            brush.clone(),
            FillRule::NonZero,
            Some(stroke),
            effect,
            is_anti_alias,
        );
    }

    /// Draws a filled or center-stroked rectangle. As with an oval,
    /// reversed sides are sorted and a collapsed axis can still stroke.
    pub fn draw_rect(&mut self, rect: Rect, paint: &Paint) {
        if paint.blend_mode_value() == BlendMode::Dst {
            return;
        }

        let Some(rect) = sorted_canvas_rect(rect) else {
            return;
        };
        if self.draw_collapsed_outline(rect, paint) {
            return;
        }
        if paint.style_value() == PaintStyle::Fill && !canvas_needs_path_effect(paint) {
            let brush = canvas_paint_brush(paint);
            if let Brush::Solid(color) = brush.as_ref() {
                let color = *color;
                self.list.push(if paint.is_anti_alias() {
                    PaintCommand::CanvasRect { rect, color }
                } else {
                    PaintCommand::HardEdgeRect { rect, color }
                });
                return;
            }
            if paint.is_anti_alias() {
                self.rrect(
                    RRect::new(rect, crate::CornerRadii::ZERO),
                    brush.into_owned().relative_to(rect.origin),
                );
                return;
            }
        }
        let mut path = Path::builder();
        path.add_rect(rect);
        self.draw_path(Arc::new(path.build()), paint, FillRule::NonZero);
    }

    fn draw_collapsed_outline(&mut self, rect: Rect, paint: &Paint) -> bool {
        if rect.size.width > 0. && rect.size.height > 0. {
            return false;
        }
        let start = rect.origin;
        let end = start + Offset::new(rect.size.width, rect.size.height);
        if paint.style_value() == PaintStyle::Stroke && start != end {
            self.draw_segment(
                start,
                end,
                &canvas_paint_brush(paint),
                Stroke {
                    cap: LineCap::Butt,
                    ..paint.stroke_value()
                },
                canvas_path_effect(paint).as_ref(),
                paint.is_anti_alias(),
            );
        }
        true
    }

    /// Draws a rounded rectangle using the paint's fill or stroke style.
    pub fn draw_rrect(&mut self, rounded: RRect, paint: &Paint) {
        if paint.blend_mode_value() == BlendMode::Dst {
            return;
        }

        if rounded.radii.is_zero() {
            self.draw_rect(rounded.rect, paint);
        } else if paint.style_value() == PaintStyle::Fill
            && paint.is_anti_alias()
            && !canvas_needs_path_effect(paint)
        {
            self.rrect(
                rounded,
                canvas_paint_brush(paint)
                    .into_owned()
                    .relative_to(rounded.rect.origin),
            );
        } else if paint.style_value() == PaintStyle::Fill && !paint.is_anti_alias() {
            let radii = rounded.radii.normalized(rounded.rect.size);
            let radii = [
                radii.top_left,
                radii.top_right,
                radii.bottom_right,
                radii.bottom_left,
            ]
            .map(|r| [r, r]);
            let path = Path::elliptical_rounded_rect(rounded.rect, radii);
            self.draw_path(Arc::new(path), paint, FillRule::NonZero);
        } else {
            let mut path = Path::builder();
            path.rounded_rect(rounded.rect, rounded.radii);
            self.draw_path(Arc::new(path.build()), paint, FillRule::NonZero);
        }
    }

    /// Draws the two rounded outlines with even-odd filling or with
    /// both boundaries stroked. The inner bounds must fit in the outer
    /// bounds; the rounded corners themselves are not a containment test.
    pub fn draw_drrect(&mut self, outer: RRect, inner: RRect, paint: &Paint) {
        let a = outer.rect;
        let b = inner.rect;
        if a.size.width <= 0. || a.size.height <= 0. {
            return;
        }
        if b.size.width <= 0. || b.size.height <= 0. {
            self.draw_rrect(outer, paint);
            return;
        }
        if b.origin.x < a.origin.x
            || b.origin.y < a.origin.y
            || b.origin.x + b.size.width > a.origin.x + a.size.width
            || b.origin.y + b.size.height > a.origin.y + a.size.height
        {
            return;
        }
        if outer == inner {
            if paint.style_value() == PaintStyle::Stroke {
                self.draw_rrect(outer, paint);
            }
            return;
        }
        let mut path = Path::builder();
        path.rounded_rect(a, outer.radii);
        path.rounded_rect(b, inner.radii);
        self.draw_path(Arc::new(path.build()), paint, FillRule::EvenOdd);
    }

    /// Fills or strokes a rounded superellipse with independent corner radii.
    pub fn draw_rsuperellipse(&mut self, shape: RSuperellipse, paint: &Paint) {
        match shape.simple_primitive() {
            Some(RSuperellipsePrimitive::Rect) => self.draw_rect(shape.rect, paint),
            Some(RSuperellipsePrimitive::Oval) => self.draw_oval(shape.rect, paint),
            None => self.draw_path(Arc::new(shape.to_path()), paint, FillRule::NonZero),
        }
    }

    /// Draws a complete oval. Reversed input sides are sorted before
    /// painting. A single collapsed axis can still produce a stroke.
    pub fn draw_oval(&mut self, oval: Rect, paint: &Paint) {
        if paint.blend_mode_value() == BlendMode::Dst {
            return;
        }

        let Some(oval) = sorted_canvas_rect(oval) else {
            return;
        };
        if self.draw_collapsed_outline(oval, paint) {
            return;
        }
        let mut path = Path::builder();
        path.add_oval(oval);
        self.draw_path(Arc::new(path.build()), paint, FillRule::NonZero);
    }

    /// Draws a circle with the given fill or stroke. Empty radii paint nothing.
    pub fn draw_circle(&mut self, center: Offset, radius: f32, paint: &Paint) {
        if !radius.is_finite() || radius <= 0. {
            return;
        }
        let Some(size) = Size::maybe_new(radius * 2., radius * 2.) else {
            return;
        };
        self.draw_oval(
            Rect::from_origin_size(center - Offset::new(radius, radius), size),
            paint,
        );
    }

    /// Draws an oval arc with radians measured clockwise from the right.
    /// With `use_center`, the arc includes both radii; otherwise only fill
    /// implicitly crosses the chord and stroke draws the curved edge alone.
    pub fn draw_arc(
        &mut self,
        oval: Rect,
        start_angle: f32,
        sweep_angle: f32,
        use_center: bool,
        paint: &Paint,
    ) {
        if paint.blend_mode_value() == BlendMode::Dst {
            return;
        }

        if oval.size.width <= 0. || oval.size.height <= 0. {
            return;
        }
        let raw_stroke = paint.stroke_value().width;
        let wide_stroke = paint.style_value() == PaintStyle::Stroke
            && raw_stroke > oval.size.width.max(oval.size.height);
        let (oval, use_center) = if wide_stroke {
            let radius = raw_stroke * 0.5;
            let Some(size) =
                Size::maybe_new(oval.size.width + raw_stroke, oval.size.height + raw_stroke)
            else {
                return;
            };
            (
                Rect::from_origin_size(oval.origin - Offset::new(radius, radius), size),
                true,
            )
        } else {
            (oval, use_center)
        };
        let Some(path) = crate::paths::canvas_arc_path(
            oval,
            start_angle,
            sweep_angle,
            use_center,
            wide_stroke || paint.style_value() == PaintStyle::Fill,
        ) else {
            return;
        };
        if wide_stroke {
            self.draw_path(Arc::new(path), &paint.clone().fill(), FillRule::NonZero);
        } else {
            self.draw_path(Arc::new(path), paint, FillRule::NonZero);
        }
    }

    /// Draws sprites from one atlas in painter order. Each sprite has a
    /// hard geometric edge; sampling and paint opacity apply per sprite.
    /// The texel is the source of the sprite color blend, and its optional
    /// constant color is the destination. A cull rectangle is only a hint.
    pub fn draw_atlas(
        &mut self,
        image: ImageHandle,
        sprites: &[crate::AtlasSprite],
        color_blend: BlendMode,
        _cull_rect: Option<Rect>,
        paint: CanvasImagePaint,
    ) {
        self.record_atlas(image, sprites.iter().copied(), color_blend, paint);
    }

    /// The packed atlas form: transforms are scale-cosine, scale-sine,
    /// translation X and Y; sources are left, top, right and bottom in
    /// decoded pixels. Optional colors are packed ARGB, one per sprite.
    #[expect(
        clippy::too_many_arguments,
        reason = "mirrors the argument list of Flutter's Canvas.drawRawAtlas"
    )]
    pub fn draw_raw_atlas(
        &mut self,
        image: ImageHandle,
        transforms: &[f32],
        sources: &[f32],
        colors: Option<&[u32]>,
        color_blend: BlendMode,
        _cull_rect: Option<Rect>,
        paint: CanvasImagePaint,
    ) -> Result<(), crate::RawAtlasError> {
        let sprites = crate::atlas::unpack_atlas_sprites(transforms, sources, colors)?;
        self.record_atlas(image, sprites, color_blend, paint);
        Ok(())
    }

    fn record_atlas(
        &mut self,
        image: ImageHandle,
        sprites: impl IntoIterator<Item = crate::AtlasSprite>,
        color_blend: BlendMode,
        paint: CanvasImagePaint,
    ) {
        let paint = CanvasImagePaint {
            is_anti_alias: false,
            ..paint
        };
        for sprite in sprites {
            let transform = sprite.transform().as_transform();
            let source = sprite.source();
            if !transform.has_drawable_area() || !drawable_image_rect(source) {
                continue;
            }
            self.save_transform(transform);
            self.draw_sampled_image(
                image.clone(),
                source,
                Rect::from_origin_size(Offset::ZERO, source.size),
                paint,
                sprite
                    .color()
                    .filter(|_| color_blend != BlendMode::Src)
                    .map(|color| (color, color_blend)),
            );
            self.restore();
        }
    }

    /// Draws the decoded image at one logical unit per source pixel.
    /// The handle's asset scale is not part of direct Canvas coordinates.
    pub fn draw_image(&mut self, image: ImageHandle, offset: Offset, paint: CanvasImagePaint) {
        let source = decoded_image_rect(&image);
        let destination = Rect::from_origin_size(offset, source.size);
        self.draw_image_rect(image, source, destination, paint);
    }

    /// Draws a source rectangle in decoded pixels. Out-of-image portions
    /// leave the corresponding destination area untouched rather than
    /// stretching the nearest edge texel to fill it.
    pub fn draw_image_rect(
        &mut self,
        image: ImageHandle,
        source: Rect,
        destination: Rect,
        paint: CanvasImagePaint,
    ) {
        self.draw_sampled_image(image, source, destination, paint, None);
    }

    fn draw_sampled_image(
        &mut self,
        image: ImageHandle,
        source: Rect,
        destination: Rect,
        paint: CanvasImagePaint,
        tint: Option<(Color, BlendMode)>,
    ) {
        if !drawable_image_rect(source) || !drawable_image_rect(destination) {
            return;
        }
        let Some(inside) = source.intersection(decoded_image_rect(&image)) else {
            return;
        };
        let destination = if source == inside {
            destination
        } else {
            let map_axis = |from: f32, span: f32, start: f32, length: f32, lo: f32, width: f32| {
                let map = |coordinate: f64| {
                    f64::from(start)
                        + (coordinate - f64::from(from)) / f64::from(span) * f64::from(length)
                };
                let lower = map(f64::from(lo));
                let upper = map(f64::from(lo) + f64::from(width));
                (lower as f32, (upper - lower) as f32)
            };
            let (x, width) = map_axis(
                source.origin.x,
                source.size.width,
                destination.origin.x,
                destination.size.width,
                inside.origin.x,
                inside.size.width,
            );
            let (y, height) = map_axis(
                source.origin.y,
                source.size.height,
                destination.origin.y,
                destination.size.height,
                inside.origin.y,
                inside.size.height,
            );
            Rect::from_origin_size(Offset::new(x, y), Size::new(width, height))
        };
        if drawable_image_rect(destination) {
            let sampling = if paint.sampling == ImageSampling::Linear {
                ImageSampling::LinearPrecise
            } else {
                paint.sampling
            };
            self.with_image_filter(paint.color_filter, |canvas| {
                if let Some((color, mode)) = tint {
                    canvas.list.push(PaintCommand::TintedAtlasSprite {
                        image,
                        source: inside,
                        destination,
                        sampling,
                        opacity: paint.opacity,
                        color,
                        mode,
                    });
                } else {
                    canvas.image_with_paint(
                        image,
                        inside,
                        destination,
                        sampling,
                        paint.is_anti_alias,
                        paint.opacity,
                    );
                }
            });
        }
    }

    /// Draws nine slices around a center rectangle in decoded pixels.
    /// If the destination is too small, opposing borders shrink together
    /// and the stretchable area on that axis disappears.
    pub fn draw_image_nine(
        &mut self,
        image: ImageHandle,
        center: Rect,
        destination: Rect,
        paint: CanvasImagePaint,
    ) {
        self.draw_image_nine_scaled(image, center, destination, 1., paint);
    }

    /// Density-aware variant used by widget image painters. The center is
    /// expressed in logical image coordinates; `scale` is pixels per unit.
    pub fn draw_image_nine_scaled(
        &mut self,
        image: ImageHandle,
        center: Rect,
        destination: Rect,
        scale: f32,
        paint: CanvasImagePaint,
    ) {
        if !drawable_image_rect(destination) || !scale.is_finite() || scale <= 0. {
            return;
        }
        let image_rect = decoded_image_rect(&image);
        let left = (center.origin.x * scale).round();
        let top = (center.origin.y * scale).round();
        let right = ((center.origin.x + center.size.width) * scale).round();
        let bottom = ((center.origin.y + center.size.height) * scale).round();
        let valid = 0. <= left
            && left < right
            && right <= image_rect.size.width
            && 0. <= top
            && top < bottom
            && bottom <= image_rect.size.height;
        if !valid {
            // The software reference uses one full-image draw when
            // the rounded center is empty or outside the decoded image.
            self.draw_image_rect(
                image,
                image_rect,
                destination,
                CanvasImagePaint {
                    is_anti_alias: false,
                    ..paint
                },
            );
            return;
        }
        let split = |start: f32, end: f32, total: f32, origin: f32, extent: f32| {
            let (low, high) = (start / scale, (total - end) / scale);
            let edge = origin + extent;
            let (first, second) = if low + high >= extent && low + high > 0. {
                let ratio = if (low + high).is_finite() {
                    low / (low + high)
                } else {
                    start / (start + total - end)
                };
                let meeting = origin + extent * ratio;
                (meeting, meeting)
            } else {
                let first = origin + low;
                (first, (edge - high).max(first))
            };
            ([0., start, end, total], [origin, first, second, edge])
        };
        let (sx, dx) = split(
            left,
            right,
            image_rect.size.width,
            destination.origin.x,
            destination.size.width,
        );
        let (sy, dy) = split(
            top,
            bottom,
            image_rect.size.height,
            destination.origin.y,
            destination.size.height,
        );
        let sampling = if paint.sampling == ImageSampling::Nearest {
            ImageSampling::Nearest
        } else {
            ImageSampling::LinearClamped
        };
        // The patches must meet on one hard edge. Independent geometric
        // AA would make seams/translucent overlaps inside the same image.
        self.with_image_filter(paint.color_filter, |canvas| {
            for row in 0..3 {
                for column in 0..3 {
                    let source = Rect::from_origin_size(
                        Offset::new(sx[column], sy[row]),
                        Size::new(sx[column + 1] - sx[column], sy[row + 1] - sy[row]),
                    );
                    let target = Rect::from_origin_size(
                        Offset::new(dx[column], dy[row]),
                        Size::new(dx[column + 1] - dx[column], dy[row + 1] - dy[row]),
                    );
                    if drawable_image_rect(source) && drawable_image_rect(target) {
                        canvas.image_with_paint(
                            image.clone(),
                            source,
                            target,
                            sampling,
                            false,
                            paint.opacity,
                        );
                    }
                }
            }
        });
    }

    fn with_image_filter(&mut self, filter: Option<ColorFilter>, draw: impl FnOnce(&mut Self)) {
        if let Some(filter) = filter.filter(|filter| !filter.is_identity()) {
            self.list.push(PaintCommand::PushImageColorFilter {
                filter: Arc::new(filter),
            });
            draw(self);
            self.list.push(PaintCommand::PopEffect);
        } else {
            draw(self);
        }
    }

    pub fn image(&mut self, image: ImageHandle, source: Rect, destination: Rect) {
        self.image_with_sampling(image, source, destination, ImageSampling::Linear);
    }
    pub fn image_with_sampling(
        &mut self,
        image: ImageHandle,
        source: Rect,
        destination: Rect,
        sampling: ImageSampling,
    ) {
        self.image_with_edge_antialiasing(image, source, destination, sampling, false);
    }

    /// Draws a sampled image with optional antialiasing of the destination edge.
    pub fn image_with_edge_antialiasing(
        &mut self,
        image: ImageHandle,
        source: Rect,
        destination: Rect,
        sampling: ImageSampling,
        is_anti_alias: bool,
    ) {
        self.image_with_paint(image, source, destination, sampling, is_anti_alias, 1.);
    }

    /// Draws one image with independent sampling, edge coverage, and opacity.
    /// Multiple draws may overlap; each applies its own opacity before blending.
    pub fn image_with_paint(
        &mut self,
        image: ImageHandle,
        source: Rect,
        destination: Rect,
        sampling: ImageSampling,
        is_anti_alias: bool,
        opacity: f32,
    ) {
        self.list.push(PaintCommand::Image {
            image,
            source,
            destination,
            sampling,
            is_anti_alias,
            opacity,
        });
    }

    /// Draws a frame that already lives on the GPU over `destination`.
    pub fn external_texture(
        &mut self,
        frame: ExternalTextureFrame,
        destination: Rect,
        sampling: ImageSampling,
    ) {
        self.list.push(PaintCommand::ExternalTexture {
            frame,
            destination,
            sampling,
        });
    }
    pub fn glyph_run(&mut self, run: Arc<GlyphRun>, color: Color) {
        self.list.push(PaintCommand::GlyphRun { run, color });
    }

    /// Clears the covered pixels without affecting transparent glyph bounds.
    pub fn clear_glyph_run(&mut self, run: Arc<GlyphRun>) {
        self.list.push(PaintCommand::ClearGlyphRun { run });
    }
    /// Draws a validated triangle mesh with a uniform source-over color.
    /// Hardware triangle coverage keeps shared edges from double-blending;
    /// genuinely overlapping triangles still blend in the recorded order.
    pub fn draw_solid_vertices(&mut self, vertices: &crate::Vertices, color: Color) {
        if color.alpha != 0 && !vertices.triangle_indices().is_empty() {
            self.list.push(PaintCommand::SolidVertices {
                vertices: vertices.clone(),
                color,
            });
        }
    }
    /// Interpolates premultiplied vertex colors and applies source opacity.
    /// Blends each triangle source-over without a Paint shader.
    ///
    /// # Errors
    ///
    /// Returns an error if the mesh does not have vertex colors.
    pub fn draw_colored_vertices(
        &mut self,
        vertices: &crate::Vertices,
        opacity: f32,
    ) -> Result<(), crate::VerticesError> {
        if vertices.colors().is_none() {
            return Err(crate::VerticesError::MissingColors);
        }
        let opacity = (crate::normalize_opacity(opacity) * 255.).round() as u8;
        if opacity != 0 && !vertices.triangle_indices().is_empty() {
            self.list.push(PaintCommand::ColoredVertices {
                vertices: vertices.clone(),
                opacity,
            });
        }
        Ok(())
    }
    /// Shades a triangle mesh with a linear gradient. With vertex colors,
    /// `color_blend` combines the shader (source) and vertex color
    /// (destination). The result is faded and drawn source-over.
    pub fn draw_linear_gradient_vertices(
        &mut self,
        vertices: &crate::Vertices,
        shader: crate::LinearGradient,
        color_blend: BlendMode,
        opacity: f32,
    ) {
        self.record_gradient_vertices(vertices, shader.into(), color_blend, opacity);
    }

    /// Shades a mesh with a linear, radial, or sweep gradient. The shader
    /// is the source of `color_blend`; vertex color is its destination.
    /// The resulting source is drawn source-over with the supplied opacity.
    ///
    /// # Errors
    ///
    /// Returns an error if a solid brush is supplied instead of a gradient.
    pub fn draw_gradient_vertices(
        &mut self,
        vertices: &crate::Vertices,
        shader: Brush,
        color_blend: BlendMode,
        opacity: f32,
    ) -> Result<(), crate::VerticesError> {
        if matches!(shader, Brush::Solid(_)) {
            return Err(crate::VerticesError::GradientRequired);
        }
        self.record_gradient_vertices(vertices, shader, color_blend, opacity);
        Ok(())
    }

    fn record_gradient_vertices(
        &mut self,
        vertices: &crate::Vertices,
        shader: Brush,
        color_blend: BlendMode,
        opacity: f32,
    ) {
        let opacity = (crate::normalize_opacity(opacity) * 255.).round() as u8;
        if opacity != 0 && !vertices.triangle_indices().is_empty() {
            self.list.push(PaintCommand::GradientVertices {
                vertices: vertices.clone(),
                shader,
                color_blend,
                opacity,
            });
        }
    }
    fn push_canvas_state(&mut self, kind: SaveKind, is_save: bool) {
        self.saves.push(CanvasStateEntry { kind, is_save });
        self.save_depth += usize::from(is_save);
    }

    /// Saves the caller's transform and clip together. Transform and clip
    /// changes on this frame do not add more save levels.
    pub fn save(&mut self) {
        self.push_canvas_state(SaveKind::Scope, true);
    }

    /// Changes the current affine transform without adding a save.
    pub fn transform_affine(&mut self, transform: Transform) {
        self.push_canvas_state(SaveKind::Transform, false);
        self.list.push(PaintCommand::PushTransform { transform });
    }

    /// Translates the current frame without adding a save.
    pub fn translate(&mut self, dx: f32, dy: f32) {
        self.transform_affine(Transform::translation(Offset::new(dx, dy)));
    }

    /// Scales both axes in the current local coordinate system.
    pub fn scale(&mut self, factor: f32) {
        self.transform_affine(Transform::scale(factor));
    }

    /// Scales the horizontal and vertical axes independently.
    pub fn scale_non_uniform(&mut self, x: f32, y: f32) {
        self.transform_affine(Transform::scale_non_uniform(x, y));
    }

    /// Rotates clockwise about the current local origin, in radians.
    pub fn rotate(&mut self, radians: f32) {
        self.transform_affine(Transform::rotation(radians));
    }

    /// Skews in local coordinates by horizontal and vertical factors.
    pub fn skew(&mut self, x: f32, y: f32) {
        self.transform_affine(Transform::skew(x, y));
    }

    /// Returns the affine transform active at this point in the recording.
    /// Restored scopes and the internal transforms of a balanced picture
    /// do not affect the result.
    #[must_use]
    pub fn current_transform(&self) -> Transform {
        // Query on demand so ordinary recording does not duplicate the
        // transform stack. Reading backward also avoids temporary storage.
        let mut closed = 0_usize;
        let mut current = Transform::IDENTITY;
        for command in self.list.commands().iter().rev() {
            match command {
                PaintCommand::PopTransform => closed += 1,
                PaintCommand::PushTransform { .. } if closed != 0 => closed -= 1,
                PaintCommand::PushTransform { transform } => current = transform.then(current),
                _ => {}
            }
        }
        current
    }

    /// Changes the current rectangular clip without adding a save.
    pub fn clip_rect(&mut self, rect: Rect, op: ClipOp, is_anti_alias: bool) {
        self.record_clip_rect(rect, op, is_anti_alias, false);
    }

    pub fn save_transform(&mut self, transform: Transform) {
        self.push_canvas_state(SaveKind::Transform, true);
        self.list.push(PaintCommand::PushTransform { transform });
    }
    pub fn save_clip(&mut self, rect: Rect) {
        self.record_clip_rect(rect, ClipOp::Intersect, false, true);
    }
    /// Saves a rectangular clip, either keeping or removing the rectangle.
    /// Restore once to recover the previous clip.
    pub fn save_clip_rect(&mut self, rect: Rect, op: ClipOp, is_anti_alias: bool) {
        self.record_clip_rect(rect, op, is_anti_alias, true);
    }

    fn record_clip_rect(&mut self, rect: Rect, op: ClipOp, is_anti_alias: bool, is_save: bool) {
        self.push_canvas_state(SaveKind::Clip, is_save);
        self.list.push(match op {
            ClipOp::Intersect if is_anti_alias => PaintCommand::PushClipRRect {
                rrect: RRect::uniform(rect, 0.),
                coverage: ClipCoverage::AntiAlias,
                isolation: None,
            },
            ClipOp::Intersect => PaintCommand::PushClip { rect },
            ClipOp::Difference => PaintCommand::PushClipRectDifference {
                rect,
                is_anti_alias,
            },
        });
    }
    /// Saves an antialiased rounded clip, the default of Flutter's Canvas.
    pub fn save_clip_rrect(&mut self, rrect: RRect) {
        self.save_clip_rrect_with_coverage(rrect, ClipCoverage::AntiAlias);
    }
    pub fn save_clip_rrect_with_coverage(&mut self, rrect: RRect, coverage: ClipCoverage) {
        self.record_clip_rrect(rrect, coverage, true);
    }

    /// Intersects the current scope with a rounded rectangle without saving.
    pub fn clip_rrect(&mut self, rrect: RRect, is_anti_alias: bool) {
        self.record_clip_rrect(
            rrect,
            if is_anti_alias {
                ClipCoverage::AntiAlias
            } else {
                ClipCoverage::HardEdge
            },
            false,
        );
    }

    fn record_clip_rrect(&mut self, rrect: RRect, coverage: ClipCoverage, is_save: bool) {
        self.push_canvas_state(SaveKind::Clip, is_save);
        self.list.push(PaintCommand::PushClipRRect {
            rrect,
            coverage,
            isolation: None,
        });
    }
    /// Saves an antialiased rounded-superellipse clip.
    pub fn save_clip_rsuperellipse(&mut self, shape: RSuperellipse) {
        self.save_clip_rsuperellipse_with_coverage(shape, ClipCoverage::AntiAlias);
    }

    /// Saves a rounded-superellipse clip with explicit edge coverage.
    pub fn save_clip_rsuperellipse_with_coverage(
        &mut self,
        shape: RSuperellipse,
        coverage: ClipCoverage,
    ) {
        self.record_clip_rsuperellipse(shape, coverage, true);
    }

    /// Clips the current frame to an antialiased rounded superellipse without saving.
    pub fn clip_rsuperellipse(&mut self, shape: RSuperellipse) {
        self.clip_rsuperellipse_with_coverage(shape, ClipCoverage::AntiAlias);
    }

    /// Clips the current frame without saving, with explicit edge coverage.
    pub fn clip_rsuperellipse_with_coverage(
        &mut self,
        shape: RSuperellipse,
        coverage: ClipCoverage,
    ) {
        self.record_clip_rsuperellipse(shape, coverage, false);
    }

    fn record_clip_rsuperellipse(
        &mut self,
        shape: RSuperellipse,
        coverage: ClipCoverage,
        is_save: bool,
    ) {
        match shape.simple_primitive() {
            Some(RSuperellipsePrimitive::Rect) if coverage == ClipCoverage::HardEdge => {
                self.record_clip_rect(shape.rect, ClipOp::Intersect, false, is_save);
            }
            Some(RSuperellipsePrimitive::Rect) => {
                self.record_clip_rrect(RRect::uniform(shape.rect, 0.), coverage, is_save);
            }
            Some(RSuperellipsePrimitive::Oval) => {
                self.record_clip_oval(shape.rect, coverage, is_save);
            }
            None => self.record_clip_path(
                Arc::new(shape.to_path()),
                FillRule::NonZero,
                coverage,
                is_save,
            ),
        }
    }

    pub fn save_clip_oval(&mut self, rect: Rect) {
        self.save_clip_oval_with_coverage(rect, ClipCoverage::HardEdge);
    }

    pub fn save_clip_oval_with_coverage(&mut self, rect: Rect, coverage: ClipCoverage) {
        self.record_clip_oval(rect, coverage, true);
    }

    fn record_clip_oval(&mut self, rect: Rect, coverage: ClipCoverage, is_save: bool) {
        self.push_canvas_state(SaveKind::Clip, is_save);
        self.list.push(PaintCommand::PushClipOval {
            rect,
            coverage,
            isolation: None,
            clip_transform: None,
        });
    }
    pub fn save_clip_path(&mut self, path: Arc<Path>, fill_rule: FillRule) {
        self.save_clip_path_with_coverage(path, fill_rule, ClipCoverage::HardEdge);
    }
    pub fn save_clip_path_with_coverage(
        &mut self,
        path: Arc<Path>,
        fill_rule: FillRule,
        coverage: ClipCoverage,
    ) {
        self.record_clip_path(path, fill_rule, coverage, true);
    }

    /// Intersects the current scope with a path using its stored fill rule.
    /// This does not create a separate save level.
    pub fn clip_path(&mut self, path: Arc<Path>, is_anti_alias: bool) {
        let fill_rule = path.fill_rule();
        self.record_clip_path(
            path,
            fill_rule,
            if is_anti_alias {
                ClipCoverage::AntiAlias
            } else {
                ClipCoverage::HardEdge
            },
            false,
        );
    }

    fn record_clip_path(
        &mut self,
        path: Arc<Path>,
        fill_rule: FillRule,
        coverage: ClipCoverage,
        is_save: bool,
    ) {
        self.push_canvas_state(SaveKind::Clip, is_save);
        self.list.push(PaintCommand::PushClipPath {
            path,
            fill_rule,
            coverage,
            isolation: None,
        });
    }
    /// Saves a source-over layer and applies opacity once when restored.
    ///
    /// Draws inside the group see a transparent destination rather than the
    /// outer canvas. An optional local rectangle bounds the group's pixels;
    /// it does not clip draws after the matching restore. Opacity is clamped
    /// and rounded to Flutter's eight-bit paint alpha.
    pub fn save_opacity_layer(&mut self, bounds: Option<Rect>, opacity: f32) {
        self.save_layer(
            bounds,
            CanvasLayerPaint {
                opacity,
                ..CanvasLayerPaint::default()
            },
        );
    }
    /// Saves a layer. Restore fades its source, color filters it, then blends
    /// it once. Use [`Self::save_layer_filtered`] for an image filter.
    pub fn save_layer(&mut self, bounds: Option<Rect>, mut paint: CanvasLayerPaint) {
        paint.opacity = crate::flutter_layer_opacity(paint.opacity);
        self.push_canvas_state(SaveKind::Layer, true);
        self.list.push(PaintCommand::PushCanvasLayer {
            bounds,
            paint: Arc::new(paint),
        });
    }
    /// Saves a layer with an image filter over its entire composite. Restore
    /// applies the image filter, paint alpha and color filter, then blends it
    /// once into the original canvas. Shader and mask filter do not apply to
    /// a save layer, consistent with Flutter's saveLayer attributes.
    pub fn save_layer_filtered(
        &mut self,
        bounds: Option<Rect>,
        mut paint: CanvasLayerPaint,
        filter: impl Into<crate::ImageFilter>,
    ) {
        paint.opacity = crate::flutter_layer_opacity(paint.opacity);
        self.push_canvas_state(SaveKind::Layer, true);
        self.list.push(PaintCommand::PushCanvasFilterLayer {
            bounds,
            paint: Arc::new(paint),
            filter: Arc::new(filter.into()),
        });
    }

    /// Number of saves that still need a matching restore.
    #[must_use]
    pub const fn save_depth(&self) -> usize {
        self.save_depth
    }

    /// Number of saved frames including the initial Canvas state.
    #[must_use]
    pub const fn save_count(&self) -> usize {
        self.save_depth + 1
    }

    /// Restores to a previous save count. Zero means the initial frame;
    /// counts above the current count leave the Canvas unchanged.
    pub fn restore_to_count(&mut self, count: usize) {
        while self.save_count() > count.max(1) {
            self.restore();
        }
    }

    /// Restores the latest saved frame. At the initial frame it has no effect.
    /// Use [Self::try_restore] to detect an extra restore.
    pub fn restore(&mut self) {
        if self.try_restore().is_err() {
            self.list.recording_scope_imbalance =
                self.list.recording_scope_imbalance.saturating_sub(1);
        }
    }

    /// Restores a saved frame and diagnoses an unmatched restore.
    ///
    /// # Errors
    ///
    /// [`UnbalancedCanvas`] if there is no save to restore.
    pub fn try_restore(&mut self) -> Result<(), UnbalancedCanvas> {
        if self.save_depth == 0 {
            return Err(UnbalancedCanvas::RestoreWithoutSave);
        }
        while let Some(entry) = self.saves.pop() {
            self.close_canvas_state(entry.kind);
            if entry.is_save {
                self.save_depth -= 1;
                return Ok(());
            }
        }
        unreachable!("nonzero Canvas save depth requires a save entry");
    }

    fn close_canvas_state(&mut self, kind: SaveKind) {
        match kind {
            SaveKind::Scope => {}
            SaveKind::Transform => self.list.push(PaintCommand::PopTransform),
            SaveKind::Clip => self.list.push(PaintCommand::PopClip),
            SaveKind::Layer => self.list.push(PaintCommand::PopEffect),
        }
    }
    /// Finishes recording, restoring open frames before returning the picture.
    /// Use [Self::try_finish] to require explicit balance.
    #[must_use]
    pub fn finish(mut self) -> DisplayList {
        if self.list.recording_scope_imbalance == 0 {
            self.list.recording_scope_imbalance =
                i32::try_from(self.save_depth).unwrap_or(i32::MAX);
        }
        self.restore_to_count(1);
        self.finish_initial_frame()
    }

    /// Finishes recording only if all saved frames were explicitly restored.
    /// # Errors
    ///
    /// [`UnbalancedCanvas`] if a save has no matching restore.
    pub fn try_finish(self) -> Result<DisplayList, UnbalancedCanvas> {
        if self.save_depth != 0 {
            return Err(UnbalancedCanvas::UnclosedSaves {
                count: self.save_depth,
            });
        }
        Ok(self.finish_initial_frame())
    }

    fn finish_initial_frame(mut self) -> DisplayList {
        // Changes made in the initial frame last to the end of the
        // recording, but cannot leak when the picture is replayed.
        while let Some(entry) = self.saves.pop() {
            self.close_canvas_state(entry.kind);
        }
        self.list
    }
}

/// `commands` with `table`'s slots applied: translation slots become
/// transforms, opacity slots set the alpha of the group they bracket.
fn apply_slots(
    commands: impl Iterator<Item = PaintCommand>,
    table: &crate::SlotTable,
) -> Vec<PaintCommand> {
    // World transforms of the enclosing transforms, to express a slot's
    // world-space change in the local space it is pushed in.
    let mut worlds = vec![Transform::IDENTITY];
    // Each enclosing slot: the placement applied around it, and whether
    // it pushed a transform.
    let mut slots = vec![(Transform::IDENTITY, false)];
    let mut alpha = None;
    let mut output = Vec::new();
    for mut command in commands {
        let world = worlds.last().copied().unwrap_or(Transform::IDENTITY);
        match &mut command {
            PaintCommand::PushTransform { transform } => worlds.push(world.then(*transform)),
            PaintCommand::PopTransform => {
                worlds.pop();
            }
            PaintCommand::PushSlot { slot, kind } => {
                let entry = table.entry(*slot);
                let applied = slots.last().map_or(Transform::IDENTITY, |slot| slot.0);
                let translates = *kind == crate::SlotKind::Translation;
                let placement = table.placement(*slot, entry);
                slots.push((placement, translates));
                if translates {
                    // The world moves by the offset: moved ∘ world = world ∘ local.
                    let moved = placement.then(applied.inverse_translation());
                    let local = world
                        .inverse()
                        .map_or(moved, |inverse| inverse.then(moved).then(world));
                    worlds.push(world.then(local));
                    output.push(PaintCommand::PushTransform { transform: local });
                } else {
                    alpha = Some(entry.opacity);
                }
                continue;
            }
            PaintCommand::PopSlot => {
                if slots.pop().is_some_and(|(_, translated)| translated) {
                    worlds.pop();
                    output.push(PaintCommand::PopTransform);
                }
                continue;
            }
            PaintCommand::PushOpacity { alpha: group, .. } => {
                if let Some(alpha) = alpha.take() {
                    *group = alpha;
                }
            }
            _ => {}
        }
        output.push(command);
    }
    output
}
