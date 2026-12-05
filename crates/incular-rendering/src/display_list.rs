use crate::compositor::LayerId;
use crate::effects::{
    BlendMode, BlurProfile, ColorFilter, DropShadowEffect, GaussianBlur, ImageFilter, Morphology,
};
use crate::geometry::RRect;
use crate::glyphs::GlyphRun;
use crate::gradients::Brush;
use crate::paint::{Border, FillRule, Paint, PaintStyle, Stroke};
use crate::paths::Path;
use incular_config::Axis;
use incular_core::{Color, IdGenerator, Matrix4, Rect, Size, Transform};
use incular_image::ImageHandle;
use std::sync::Arc;

/// Flutter's `BackdropKey`: backdrop filters sharing a key in one frame
/// sample the backdrop once, as it is when the first of them is reached,
/// instead of each sampling what the filters before it drew. A backend may
/// reuse that one capture for all of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BackdropKey(u64);

impl BackdropKey {
    /// A key no other call returns.
    #[must_use]
    pub fn new() -> Self {
        static NEXT: IdGenerator = IdGenerator::new();
        Self(NEXT.next())
    }
}

impl Default for BackdropKey {
    fn default() -> Self {
        Self::new()
    }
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
    /// A solid rectangle rasterized without fractional edge coverage.
    HardEdgeRect {
        rect: Rect,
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
    /// Draws an immutable layer recording through a retained GPU raster.
    /// The backend caches its texture independently of destination geometry.
    LayerImage {
        image: Arc<crate::LayerImageScene>,
        destination: Rect,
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
        clip_transform: Option<Transform>,
    },
    PushClipPath {
        path: Arc<Path>,
        fill_rule: FillRule,
        coverage: ClipCoverage,
        /// Retained source identity for a clip masked once after isolation.
        isolation: Option<ClipIsolation>,
    },
    PopClip,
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
        sample_bounds: Option<BlurSampleBounds>,
        generation: u64,
        bounds: Rect,
    },
    /// Begins a retained dilation or erosion stage over its child output.
    PushMorphology {
        layer: LayerId,
        filter: Morphology,
        /// Maps filter-local units into the isolated source's raster grid.
        stage: Transform,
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
        filter: ColorFilter,
        generation: u64,
        bounds: Rect,
    },
    /// Applies a paint color filter to each enclosed image sample before
    /// geometric coverage. Non-image commands are not filtered.
    PushImageColorFilter {
        filter: ColorFilter,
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
        shader: Brush,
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
        blur: GaussianBlur,
        blend_mode: BlendMode,
        enabled: bool,
        /// Filter-local to scene transform, if the compositor already
        /// flattened its ancestors into absolute child coordinates.
        stage: Option<Arc<Transform>>,
        /// Flutter's `ImageFilter.matrix`: when set, the backdrop is
        /// transformed by it, in the stage's coordinates, instead of blurred.
        matrix: Option<Arc<Transform>>,
        /// A general filter (Flutter's `ImageFilter`, such as a colour
        /// filter or a composition). When set, it is the whole filter and
        /// `blur` and `matrix` are ignored.
        image_filter: Option<Arc<ImageFilter>>,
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
        matrix: Transform,
        /// Maps the stage's coordinates to the target's logical ones.
        stage: Arc<Transform>,
        sampling: ImageSampling,
        generation: u64,
        bounds: Rect,
        filtered_bounds: Rect,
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
    Nearest,
    /// Linear filtering within and between mip levels when minifying.
    LinearMipmap,
    /// Mitchell-Netravali sampling of an image or isolated matrix source.
    MatrixCubic,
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
pub struct PictureRef(Arc<DisplayList>);

impl PictureRef {
    pub(crate) fn new(picture: Arc<DisplayList>) -> Self {
        debug_assert!(!picture.has_pictures, "picture references do not nest");
        Self(picture)
    }

    /// The referenced recording.
    #[must_use]
    pub fn display_list(&self) -> &DisplayList {
        &self.0
    }

    /// The referenced recording's commands.
    #[must_use]
    pub fn commands(&self) -> &[PaintCommand] {
        self.0.commands()
    }
}

impl PartialEq for PictureRef {
    /// A retained picture is recognized by identity before its commands are
    /// compared, so re-flattening an unchanged scene never walks them.
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self.0.same_commands(&other.0)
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

/// Recorded paint commands. Cloning is a reference-count bump; the command
/// buffer is copied only when a shared list is mutated.
#[derive(Clone, Default)]
pub struct DisplayList {
    commands: Option<Arc<Vec<PaintCommand>>>,
    retired_opacity_sources: Option<Arc<Vec<LayerId>>>,
    has_layer_images: bool,
    /// Whether any command is a [`PaintCommand::Picture`].
    has_pictures: bool,
    picture_cache_hints: PictureCacheHints,
    /// Identity of a published scene; see [`DisplayList::revision`].
    revision: Option<SceneRevision>,
    /// Current state of the scene's slots; see [`DisplayList::slot_table`].
    slots: Option<Arc<crate::SlotTable>>,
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
impl DisplayList {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            commands: None,
            retired_opacity_sources: None,
            has_layer_images: false,
            has_pictures: false,
            picture_cache_hints: PictureCacheHints::NONE,
            revision: None,
            slots: None,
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

    fn commands_mut(&mut self) -> &mut Vec<PaintCommand> {
        self.revision = None;
        self.slots = None;
        std::sync::Arc::make_mut(
            self.commands
                .get_or_insert_with(|| std::sync::Arc::new(Vec::new())),
        )
    }
    /// Whether both lists record the same commands. Lists sharing one
    /// buffer are equal without being read.
    pub(crate) fn same_commands(&self, other: &Self) -> bool {
        if self.shares_buffer(other) {
            return true;
        }
        let (a, b) = (self.commands(), other.commands());
        a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.same_as(b))
    }
    /// Whether both lists are views of one command buffer: clones of each
    /// other that neither has recorded into since. Two empty lists share
    /// nothing and report `false`.
    #[must_use]
    pub fn shares_buffer(&self, other: &Self) -> bool {
        matches!((&self.commands, &other.commands), (Some(a), Some(b)) if Arc::ptr_eq(a, b))
    }
    /// A list holding the same commands in a buffer of exactly their size
    /// that it shares with no one.
    pub(crate) fn exact_copy(&self) -> Self {
        let commands = self.commands();
        Self {
            commands: (!commands.is_empty()).then(|| Arc::new(commands.to_vec())),
            retired_opacity_sources: self.retired_opacity_sources.clone(),
            has_layer_images: self.has_layer_images,
            has_pictures: self.has_pictures,
            picture_cache_hints: self.picture_cache_hints,
            revision: self.revision,
            slots: self.slots.clone(),
        }
    }
    /// Makes room for `total` commands in one allocation, for a recording
    /// whose size is known from the previous one.
    pub(crate) fn reserve_total(&mut self, total: usize) {
        let commands = self.commands_mut();
        commands.reserve_exact(total.saturating_sub(commands.len()));
    }
    pub fn push(&mut self, command: PaintCommand) {
        match &command {
            PaintCommand::LayerImage { .. } => self.has_layer_images = true,
            PaintCommand::Picture { picture } => {
                self.has_pictures = true;
                self.has_layer_images |= picture.display_list().has_layer_images;
            }
            _ => {}
        }
        let commands = self.commands_mut();
        if commands.len() == commands.capacity() {
            // Retained pictures usually hold one or two commands. Doubling
            // from one slot avoids Vec's four-command (576-byte) minimum.
            commands.reserve_exact(commands.len().max(1));
        }
        commands.push(command);
    }
    pub fn extend_from(&mut self, other: &Self) {
        if other.is_empty() {
            return;
        }
        self.has_layer_images |= other.has_layer_images;
        self.has_pictures |= other.has_pictures;
        self.commands_mut().extend(other.commands().iter().cloned());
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
        for command in commands {
            match command {
                PaintCommand::LayerImage { .. } => self.has_layer_images = true,
                PaintCommand::Picture { picture } => {
                    self.has_pictures = true;
                    self.has_layer_images |= picture.display_list().has_layer_images;
                }
                _ => {}
            }
        }
        self.commands_mut().extend_from_slice(commands);
        true
    }

    /// Whether this list shares any picture ([`PaintCommand::Picture`]).
    #[must_use]
    pub fn has_pictures(&self) -> bool {
        self.has_pictures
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
        if !self.has_pictures && self.slots.is_none() {
            return self.clone();
        }
        let mut output = Self::new();
        let commands = expand_pictures(self.commands()).cloned();
        match self.slots.as_deref() {
            Some(table) => output.commands_mut().extend(apply_slots(commands, table)),
            None => output.commands_mut().extend(commands),
        }
        output.has_layer_images = self.has_layer_images;
        output.picture_cache_hints = self.picture_cache_hints;
        output
            .retired_opacity_sources
            .clone_from(&self.retired_opacity_sources);
        output
    }

    /// Whether this recording directly draws retained GPU layer images.
    #[must_use]
    pub fn has_layer_images(&self) -> bool {
        self.has_layer_images
    }

    fn append_commands(&mut self, other: &mut Self) {
        self.has_layer_images |= std::mem::take(&mut other.has_layer_images);
        self.has_pictures |= std::mem::take(&mut other.has_pictures);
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
        // copied command by command.
        if !self.commands().iter().any(|command| {
            matches!(
                command,
                PaintCommand::PushSurfacePartition { .. } | PaintCommand::PopSurfacePartition
            )
        }) {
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
        for child in detached.values_mut() {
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
        if !self
            .commands()
            .iter()
            .any(|command| matches!(command, PaintCommand::PushSurfacePartition { .. }))
        {
            return self;
        }
        let mut lifted = Self::lift_partitions_in(self.commands(), None, None, None);
        lifted.retired_opacity_sources = self.retired_opacity_sources;
        lifted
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
        let mut lifted = Self::lift_partitions_in(self.commands(), Some(show_order), None, None);
        lifted.retired_opacity_sources = self.retired_opacity_sources;
        lifted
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
        let mut lifted =
            Self::lift_partitions_in(self.commands(), Some(show_order), Some(hoisted), None);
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
            raised.sort_by_key(|(order, _)| *order);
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
        output.push(PaintCommand::PopTransform);
        output
            .retired_opacity_sources
            .clone_from(&self.retired_opacity_sources);
        output
    }

    /// Conservatively proves that the first visual operation covers the entire
    /// target with an opaque axis-aligned rectangle.
    ///
    /// This is intentionally stricter than a general coverage analysis. A
    /// backend may use it before presenting through an opaque native surface;
    /// returning `false` means "not proven" and must never be interpreted as
    /// transparency being unnecessary.
    #[must_use]
    pub fn begins_with_opaque_surface_rect(&self, surface_size: Size) -> bool {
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
                PaintCommand::Rect { rect, color } | PaintCommand::HardEdgeRect { rect, color } => {
                    if color.alpha != u8::MAX {
                        return false;
                    }
                    let world = transforms
                        .last()
                        .expect("root transform")
                        .transform_rect_bbox(*rect);
                    const EPSILON: f32 = 0.01;
                    return world.origin.x <= EPSILON
                        && world.origin.y <= EPSILON
                        && world.origin.x + world.size.width >= surface_size.width - EPSILON
                        && world.origin.y + world.size.height >= surface_size.height - EPSILON;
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
        self.commands.as_deref().map_or(&[], Vec::as_slice)
    }
    #[must_use]
    pub fn len(&self) -> usize {
        self.commands().len()
    }
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.commands().is_empty()
    }
    /// Removes every command, keeping the allocation for the next recording.
    pub fn clear(&mut self) {
        self.revision = None;
        self.slots = None;
        self.retired_opacity_sources = None;
        self.has_layer_images = false;
        self.has_pictures = false;
        self.picture_cache_hints = PictureCacheHints::NONE;
        if let Some(commands) = self.commands.as_mut() {
            match std::sync::Arc::get_mut(commands) {
                Some(unique) => unique.clear(),
                None => self.commands = None,
            }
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

#[derive(Default)]
pub struct Canvas {
    list: DisplayList,
    saves: Vec<SaveKind>,
}
#[derive(Clone, Copy)]
enum SaveKind {
    Transform,
    Clip,
}
impl Canvas {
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
    /// Blend and color-filter metadata remain available on the paint for a
    /// compositor/backend that needs them; the retained path geometry itself
    /// is never duplicated into a second command representation.
    pub fn draw_path(&mut self, path: Arc<Path>, paint: &Paint, fill_rule: FillRule) {
        match paint.style_value() {
            PaintStyle::Fill => self.fill_path(path, paint.brush_value().clone(), fill_rule),
            PaintStyle::Stroke => {
                self.stroke_path(path, paint.brush_value().clone(), paint.stroke_value())
            }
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
    pub fn glyph_run(&mut self, run: Arc<GlyphRun>, color: Color) {
        self.list.push(PaintCommand::GlyphRun { run, color });
    }

    /// Clears the covered pixels without affecting transparent glyph bounds.
    pub fn clear_glyph_run(&mut self, run: Arc<GlyphRun>) {
        self.list.push(PaintCommand::ClearGlyphRun { run });
    }
    pub fn save_transform(&mut self, transform: Transform) {
        self.saves.push(SaveKind::Transform);
        self.list.push(PaintCommand::PushTransform { transform });
    }
    pub fn save_clip(&mut self, rect: Rect) {
        self.saves.push(SaveKind::Clip);
        self.list.push(PaintCommand::PushClip { rect });
    }
    /// Saves an antialiased rounded clip, the default of Flutter's Canvas.
    pub fn save_clip_rrect(&mut self, rrect: RRect) {
        self.save_clip_rrect_with_coverage(rrect, ClipCoverage::AntiAlias);
    }
    pub fn save_clip_rrect_with_coverage(&mut self, rrect: RRect, coverage: ClipCoverage) {
        self.saves.push(SaveKind::Clip);
        self.list.push(PaintCommand::PushClipRRect {
            rrect,
            coverage,
            isolation: None,
        });
    }
    pub fn save_clip_oval(&mut self, rect: Rect) {
        self.save_clip_oval_with_coverage(rect, ClipCoverage::HardEdge);
    }
    pub fn save_clip_oval_with_coverage(&mut self, rect: Rect, coverage: ClipCoverage) {
        self.saves.push(SaveKind::Clip);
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
        self.saves.push(SaveKind::Clip);
        self.list.push(PaintCommand::PushClipPath {
            path,
            fill_rule,
            coverage,
            isolation: None,
        });
    }
    /// Number of transform or clip saves that still need a matching restore.
    #[must_use]
    pub const fn save_depth(&self) -> usize {
        self.saves.len()
    }

    /// Pops the most recent save (transform or clip).
    ///
    /// # Panics
    ///
    /// Panics if there is no save to restore; use [`Self::try_restore`] for
    /// untrusted input.
    pub fn restore(&mut self) {
        self.try_restore().expect("balanced canvas restore");
    }
    /// [`Self::restore`] returning an error instead of panicking.
    ///
    /// # Errors
    ///
    /// [`UnbalancedCanvas`] if there is no save to restore.
    pub fn try_restore(&mut self) -> Result<(), UnbalancedCanvas> {
        let Some(kind) = self.saves.pop() else {
            return Err(UnbalancedCanvas::RestoreWithoutSave);
        };
        match kind {
            SaveKind::Transform => self.list.push(PaintCommand::PopTransform),
            SaveKind::Clip => self.list.push(PaintCommand::PopClip),
        }
        Ok(())
    }
    /// Finishes recording and returns the display list.
    ///
    /// # Panics
    ///
    /// Panics if a save has no matching restore; use [`Self::try_finish`]
    /// for untrusted input.
    #[must_use]
    pub fn finish(self) -> DisplayList {
        self.try_finish().expect("balanced display list")
    }
    /// [`Self::finish`] returning an error instead of panicking.
    ///
    /// # Errors
    ///
    /// [`UnbalancedCanvas`] if a save has no matching restore.
    pub fn try_finish(self) -> Result<DisplayList, UnbalancedCanvas> {
        if self.saves.is_empty() {
            Ok(self.list)
        } else {
            Err(UnbalancedCanvas::UnclosedSaves {
                count: self.saves.len(),
            })
        }
    }
}

/// `commands` with `table`'s slots applied: translation slots become
/// transforms, opacity slots set the alpha of the group they bracket.
fn apply_slots(
    commands: impl Iterator<Item = PaintCommand>,
    table: &crate::SlotTable,
) -> Vec<PaintCommand> {
    // World transforms of the enclosing transforms, to express a slot's
    // world-space offset in the local space it is pushed in.
    let mut worlds = vec![Transform::IDENTITY];
    // Each enclosing slot: the world offset applied around it, and whether
    // it pushed a transform.
    let mut slots = vec![(incular_core::Offset::ZERO, false)];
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
                let applied = slots
                    .last()
                    .map_or(incular_core::Offset::ZERO, |slot| slot.0);
                let translates = *kind == crate::SlotKind::Translation;
                slots.push((entry.offset, translates));
                if translates {
                    // The world moves by the offset: moved ∘ world = world ∘ local.
                    let moved = Transform::translation(entry.offset - applied);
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
