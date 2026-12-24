use crate::backdrop::BackdropEffect;
use crate::composition_callbacks::{
    CompositionCallbackSubscription, CompositionObservers, FlutterCompositionCallbackRemover,
};
use crate::display_list::{
    BackdropKey, ClipCoverage, ClipIsolation, DisplayList, ImageSampling, PaintCommand,
    SurfacePartitionId,
};
use crate::effects::{
    BlendMode, ColorFilter, DropShadowEffect, GaussianBlur, ImageFilter, Morphology, blur_bounds,
    drop_shadow_bounds,
};
use crate::geometry::{RRect, RSuperellipse};
use crate::gradients::Brush;
use crate::paint::FillRule;
use crate::paths::{Path, fallback_tolerance, rect_as_path, rrect_as_path};
use incular_config::Axis;
use incular_core::fast_hash::{FastHashMap, FastHashSet, remove_rare};
use incular_core::finite_or_zero;
use incular_core::recursion::{stack_is_short, with_new_stack_segment, with_recursive_tree_stack};
use incular_core::{Arena, ArenaId, Matrix4, Offset, Rect, Size, Transform};
use std::fmt::Write as _;
use std::{
    any::{Any, TypeId},
    cell::{Cell, OnceCell, RefCell},
    rc::{Rc, Weak},
    sync::Arc,
};

mod annotation_scene;
mod prefetch;
mod projective;
mod reuse;
mod slots;
use annotation_scene::AnnotationScene;
pub use prefetch::PREFETCH_MARGIN;
pub use projective::ProjectivePieces;

fn active_stretch_viewport(strength: f32, size: Size) -> Option<Rect> {
    // Flutter uses precisionErrorTolerance (1e-10) to bypass no-op filters.
    (strength.abs() > 1e-10 && size.width > 0. && size.height > 0.)
        .then(|| Rect::from_origin_size(Offset::ZERO, size))
}

/// Opaque retained compositor identity. It uses the core generational arena so
/// an ID for a removed layer can never select a later, unrelated layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LayerId(ArenaId);

/// Widget ownership of an independently composited layer in a debug build.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayerDebugCreator {
    pub tree_id: u64,
    pub element: ArenaId,
    pub widget_type: &'static str,
}

impl LayerId {
    /// Backend-only scratch identity for isolated, submission-local Canvas
    /// groups; never resolves to a retained LayerTree entry.
    #[doc(hidden)]
    #[must_use]
    pub const fn canvas_group(index: u32) -> Self {
        Self(ArenaId::from_parts(index, ArenaId::MAX_GENERATION))
    }

    /// Stable numeric form (`generation << 32 | index`) for diagnostics that
    /// must name a layer without exposing the arena type.
    #[must_use]
    pub const fn raw(self) -> u64 {
        ((self.0.generation() as u64) << 32) | self.0.index() as u64
    }
}

/// Canonical opacity representation shared by widgets, retained layers, and
/// GPU lowering. Non-finite values become transparent and finite values are
/// clamped to the physically meaningful range.
#[must_use]
pub fn normalize_opacity(alpha: f32) -> f32 {
    if alpha.is_finite() {
        alpha.clamp(0., 1.)
    } else {
        0.
    }
}

/// Widget opacity on Flutter's 8-bit layer boundary, in the compositor's
/// normalized units. Generic float effects may still use `normalize_opacity`.
#[must_use]
pub fn flutter_layer_opacity(alpha: f32) -> f32 {
    // Keep the product in the public f32 domain: decimal 0.9, for
    // example, is just below its exact value after f32 conversion, and
    // promoting it ahead of multiplication would round the half byte down.
    (normalize_opacity(alpha) * 255.).round() / 255.
}

/// Whether opacity becomes zero at Flutter's 8-bit paint threshold.
#[must_use]
pub fn opacity_is_transparent(alpha: f32) -> bool {
    f64::from(normalize_opacity(alpha)) * 255.0 < 0.5
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CompositorDiagnostics {
    pub layers: u64,
    pub picture_layers_repainted: u64,
    /// Whole-tree passes rebuilding published annotation geometry.
    pub annotation_passes: u64,
    /// Layers those passes visited: the annotated ones and those above them.
    pub annotation_visits: u64,
    pub transform_updates: u64,
    pub clip_updates: u64,
    pub layers_culled: u64,
    pub opacity_updates: u64,
    /// Single-child identity placements bypassed while recording drawing
    /// commands. Their retained IDs still own children and lifecycle state.
    pub identity_placements_elided: u64,
    /// Leader-publication passes executed (every `flatten` and every
    /// pre-semantics republish runs one, unconditionally).
    pub leader_publish_passes: u64,
    /// Leaders successfully published across those passes (cumulative, so
    /// per-pass work is the delta over a known frame window).
    pub leaders_published: u64,
    /// Layers a structural flatten copied from the previous one because
    /// nothing below them changed, instead of walking their subtrees.
    pub layers_reused: u64,
}

/// A picture placement observed while flattening. All rectangles here are in
/// logical coordinates; this is intentionally useful for CPU-side scene tests
/// and diagnostics without involving a surface or DPI scale factor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlattenedPicture {
    pub layer: LayerId,
    pub local_bounds: Rect,
    pub world_bounds: Rect,
    pub active_clip: Option<Rect>,
}

/// A type-erased application annotation carried by an annotated compositing
/// region. The value remains strongly typed at the API boundary: consumers
/// query it with [`LayerTree::find_annotation`] and receive only values of the
/// requested concrete type. Native platform adapters can therefore project
/// their own typed metadata without making the renderer depend on a platform
/// crate.
#[derive(Clone)]
pub struct Annotation {
    value: Rc<dyn Any>,
    type_id: TypeId,
}
impl Annotation {
    #[must_use]
    pub fn new<T: Any>(value: T) -> Self {
        Self {
            value: Rc::new(value),
            type_id: TypeId::of::<T>(),
        }
    }
    #[must_use]
    pub const fn value_type_id(&self) -> TypeId {
        self.type_id
    }
    #[must_use]
    pub fn downcast_ref<T: Any>(&self) -> Option<&T> {
        self.value.downcast_ref::<T>()
    }
    #[must_use]
    pub fn cloned<T: Any + Clone>(&self) -> Option<T> {
        self.downcast_ref::<T>().cloned()
    }
}
impl std::fmt::Debug for Annotation {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Annotation")
            .field("type_id", &self.type_id)
            .finish_non_exhaustive()
    }
}
impl PartialEq for Annotation {
    fn eq(&self, other: &Self) -> bool {
        self.type_id == other.type_id && Rc::ptr_eq(&self.value, &other.value)
    }
}

/// Normalized anchor used by leader/follower layers. `(-1, -1)` is the
/// top-left corner, `(0, 0)` the center, and `(1, 1)` the bottom-right.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LayerAnchor {
    pub x: f32,
    pub y: f32,
}
impl LayerAnchor {
    pub const TOP_LEFT: Self = Self { x: -1., y: -1. };

    #[must_use]
    pub fn new(x: f32, y: f32) -> Self {
        Self {
            x: finite_or_zero(x),
            y: finite_or_zero(y),
        }
    }
    #[must_use]
    pub const fn along_size(self, size: Size) -> Offset {
        Offset::new(
            size.width * (self.x + 1.) * 0.5,
            size.height * (self.y + 1.) * 0.5,
        )
    }
}

fn try_union_bounds(left: Rect, right: Rect) -> Option<Rect> {
    let x0 = left.origin.x.min(right.origin.x);
    let y0 = left.origin.y.min(right.origin.y);
    let x1 = (left.origin.x + left.size.width).max(right.origin.x + right.size.width);
    let y1 = (left.origin.y + left.size.height).max(right.origin.y + right.size.height);
    let size = Size::maybe_new(x1 - x0, y1 - y0)?;
    Some(Rect::from_origin_size(Offset::new(x0, y0), size))
}

fn join_bounds(mut bounds: impl Iterator<Item = Rect>) -> Option<Rect> {
    let first = bounds.next()?;
    bounds.try_fold(first, try_union_bounds)
}

/// World-space bounding box of a clip layer's shape, or `None` when the
/// shape is empty and clips everything away. Conservative for rounded
/// corners: the box covers the full rect. Pass only clip layers; any
/// other kind also reports `None` so a misuse culls rather than leaks.
fn clip_world_bounds(kind: &LayerKind, world_transform: Transform) -> Option<Rect> {
    match kind {
        LayerKind::ClipRect { rect, .. } => world_transform.try_transform_rect_bbox(*rect),
        LayerKind::ClipRRect { rrect, .. } => world_transform.try_transform_rect_bbox(rrect.rect),
        LayerKind::ClipOval { rect, .. } => world_transform.try_transform_rect_bbox(*rect),
        LayerKind::ClipRSuperellipse { path, .. } | LayerKind::ClipPath { path, .. } => path
            .tight_bounds()
            .and_then(|bounds| world_transform.try_transform_rect_bbox(bounds)),
        _ => None,
    }
}

/// What shape representations stay exact under a world transform.
/// Misclassification only costs a path fallback, never correctness: the
/// fallback path is exact for every affine map.
#[derive(Clone, Copy, Debug, PartialEq)]
enum ClipSpace {
    Translation,
    Scale { x: f32, y: f32 },
    General,
}

fn clip_space(world: Transform) -> ClipSpace {
    let [a, b, c, d, _, _] = world.to_kurbo().as_coeffs();
    if b == 0. && c == 0. {
        if a == 1. && d == 1. {
            ClipSpace::Translation
        } else {
            ClipSpace::Scale {
                x: a as f32,
                y: d as f32,
            }
        }
    } else {
        ClipSpace::General
    }
}

/// World-space point where a follower's anchor must land.
#[must_use]
pub fn resolve_follower_target(
    leader_transform: Transform,
    leader_size: Size,
    target_anchor: LayerAnchor,
    offset: Offset,
) -> Offset {
    let target_point = leader_transform.transform_point(target_anchor.along_size(leader_size));
    let leader_origin = leader_transform.transform_point(Offset::ZERO);
    target_point + (leader_transform.transform_point(offset) - leader_origin)
}

/// The follower uses the leader's complete affine basis, not only the
/// world-space anchor point. Its own parent is only the reference frame
/// from which a widget-side caller derives the relative transform.
#[must_use]
pub fn resolve_linked_follower_world_transform(
    leader_transform: Transform,
    leader_size: Size,
    target_anchor: LayerAnchor,
    follower_size: Size,
    follower_anchor: LayerAnchor,
    offset: Offset,
) -> Transform {
    let linked_offset =
        target_anchor.along_size(leader_size) - follower_anchor.along_size(follower_size) + offset;
    leader_transform.then(Transform::translation(linked_offset))
}

/// World-resolved fallback path retained per clip layer. At most one
/// lives on a layer: geometry updates replace it through their own
/// update path, removal drops it with the layer, and no global map or
/// transform history exists. Tolerance is a pure function of the world,
/// so world equality implies tolerance equality.
#[derive(Clone, Debug)]
struct ResolvedClipPath {
    world: Transform,
    path: Arc<Path>,
}

#[derive(Clone, Debug)]
struct LeaderData {
    tree: Weak<()>,
    owner: PublisherIdentity,
    transform: Transform,
    size: Size,
    generation: u64,
}

#[derive(Default)]
struct LeaderPublications {
    latest: Option<LeaderData>,
    // Usually empty: independently mounted trees may share a link value,
    // but they must not share its coordinate space or replace each other.
    previous: Vec<LeaderData>,
}

impl LeaderPublications {
    fn live(&self) -> impl Iterator<Item = &LeaderData> {
        self.latest
            .iter()
            .chain(self.previous.iter().rev())
            .filter(|leader| leader.tree.strong_count() != 0)
    }

    fn remove(&mut self, retire: impl Fn(&LeaderData) -> bool) {
        self.previous
            .retain(|leader| leader.tree.strong_count() != 0 && !retire(leader));
        if self
            .latest
            .as_ref()
            .is_some_and(|leader| leader.tree.strong_count() == 0 || retire(leader))
        {
            self.latest = self.previous.pop();
        }
    }
}

/// Scratch scales with reachable leaders and active dependency depth.
/// The scene already owns the parent links for all other layers.
#[derive(Default)]
struct LeaderPass {
    /// Reachable leaders in paint order, kept until the topology or a
    /// leader's link changes ([`LayerTree::forget_leader_order`]).
    leaders: Vec<(LayerId, LayerLink)>,
    collected: bool,
    states: FastHashMap<LayerId, PublishState>,
    chain: Vec<LayerId>,
    #[cfg(debug_assertions)]
    seen: FastHashSet<*const RefCell<LeaderPublications>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PublishState {
    InProgress,
    Published,
    Unresolvable,
}

/// Opaque publication owner minted per leader layer. A link may be shared
/// across layer trees whose arena indices overlap, so a tree-local
/// `LayerId` cannot name the publisher; instead each leader layer owns one
/// allocation whose identity is inseparable from the owner's lifetime.
/// Compare only with `same_owner`, never by detached address.
#[derive(Clone, Debug)]
pub struct PublisherIdentity(Rc<()>);
impl PublisherIdentity {
    pub(crate) fn new() -> Self {
        Self(Rc::new(()))
    }
    /// Whether both tokens name the same owning leader layer. Clones of
    /// one token always agree, including across layer trees.
    #[must_use]
    pub fn same_owner(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// Shared identity used to resolve a composited target and any number of
/// followers across otherwise unrelated retained subtrees of one scene.
#[derive(Clone)]
pub struct LayerLink(Rc<RefCell<LeaderPublications>>);
impl Default for LayerLink {
    fn default() -> Self {
        Self::new()
    }
}
impl std::fmt::Debug for LayerLink {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("LayerLink")
            .field("linked", &self.is_linked())
            .finish()
    }
}
impl PartialEq for LayerLink {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}
impl LayerLink {
    #[must_use]
    pub fn new() -> Self {
        Self(Rc::new(RefCell::new(LeaderPublications::default())))
    }
    #[must_use]
    pub fn is_linked(&self) -> bool {
        self.0.borrow().live().next().is_some()
    }
    #[must_use]
    pub fn leader_size(&self) -> Option<Size> {
        self.0.borrow().live().next().map(|leader| leader.size)
    }
    #[must_use]
    pub fn leader_transform(&self) -> Option<Transform> {
        self.0.borrow().live().next().map(|leader| leader.transform)
    }
    #[must_use]
    pub fn leader_generation(&self) -> u64 {
        self.0
            .borrow()
            .live()
            .next()
            .map_or(0, |leader| leader.generation)
    }
    fn placement_in(&self, tree: &Rc<()>) -> Option<(Transform, Size)> {
        self.0
            .borrow()
            .live()
            .find(|leader| std::ptr::eq(leader.tree.as_ptr(), Rc::as_ptr(tree)))
            .map(|leader| (leader.transform, leader.size))
    }
    fn source_generation_in(&self, tree: &Rc<()>) -> u64 {
        self.0
            .borrow()
            .live()
            .find(|leader| std::ptr::eq(leader.tree.as_ptr(), Rc::as_ptr(tree)))
            .map_or(0, |leader| {
                // The leader object may be unchanged while an ancestor
                // moves it. Cache the resolved placement that actually
                // reaches its follower, not just the leader's own revision.
                0xc521_2b3a_87c3_5f49
                    ^ leader.generation
                    ^ transform_generation(leader.transform).rotate_left(17)
                    ^ u64::from(leader.size.width.to_bits()).rotate_left(31)
                    ^ u64::from(leader.size.height.to_bits()).rotate_left(43)
            })
    }

    /// Releases the publication only when `owner` made it. Removing or
    /// rebinding any other leader layer must not disturb the winner.
    fn clear_if_owned_by(&self, owner: &PublisherIdentity) {
        self.0
            .borrow_mut()
            .remove(|leader| leader.owner.same_owner(owner));
    }
    /// Resets only this frame's scene. Its resolution pass republishes every
    /// live leader right after, so no reader observes the gap.
    fn clear_publication(&self, tree: &Rc<()>) {
        self.0
            .borrow_mut()
            .remove(|leader| std::ptr::eq(leader.tree.as_ptr(), Rc::as_ptr(tree)));
    }
    fn publish(
        &self,
        tree: &Rc<()>,
        owner: PublisherIdentity,
        transform: Transform,
        size: Size,
        generation: u64,
    ) {
        // One target per link in a scene: the first resolvable leader in paint order
        // wins. Keeping that rule deterministic is preferable to allowing
        // a later subtree to move an already published follower.
        if self.placement_in(tree).is_some() {
            return;
        }
        let mut state = self.0.borrow_mut();
        if let Some(former) = state.latest.replace(LeaderData {
            tree: Rc::downgrade(tree),
            owner,
            transform,
            size,
            generation,
        }) && former.tree.strong_count() != 0
        {
            state.previous.push(former);
        }
    }
}

/// Annotation placement captured by the most recent layer flatten. A `None`
/// bounds value represents `sized: false`, which participates at every point
/// in the scene subject to ancestor clipping.
#[derive(Clone, Debug, PartialEq)]
pub struct FlattenedAnnotation {
    pub annotation: Annotation,
    pub world_bounds: Option<Rect>,
}

/// One typed annotation and the point in its own local coordinate system.
#[derive(Clone, Debug, PartialEq)]
pub struct AnnotationEntry<T> {
    pub annotation: T,
    pub local_position: Offset,
}

/// Optional geometry and occlusion behavior for an annotated layer.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AnnotationSearchOptions {
    /// Moves the annotation within this layer without moving its children.
    pub offset: Offset,
    /// Stops the search of lower siblings after a matching hit.
    pub opaque: bool,
}

/// The exact geometry for a retained clip, independent of its widget type.
#[doc(hidden)]
pub enum LayerClipGeometry {
    Rect(Rect),
    RRect(RRect),
    Oval(Rect),
    RSuperellipse(RSuperellipse),
    Path(Arc<Path>),
}

#[derive(Clone, Debug)]
pub enum LayerKind {
    Picture {
        display_list: Arc<DisplayList>,
        bounds: Rect,
    },
    Transform {
        transform: Transform,
        /// Flutter `Transform.filterQuality`: when set, the subtree is
        /// rasterized untransformed and resampled through the transform
        /// with this sampling (an `ImageFilter.matrix` stage) instead of
        /// being drawn through it.
        sampling: Option<ImageSampling>,
    },
    /// Isolated perspective transform of the subtree's local z=0 plane.
    ProjectiveTransform {
        matrix: Arc<Matrix4>,
        pieces: Option<Arc<ProjectivePieces>>,
    },
    /// Groups the primary pieces of projective child layers under a single
    /// opacity pass, then composites their center bands at full alpha.
    ProjectiveBandGroup {
        alpha: f32,
        viewport: Rect,
    },
    ClipRect {
        rect: Rect,
        coverage: ClipCoverage,
    },
    ClipRRect {
        rrect: RRect,
        coverage: ClipCoverage,
    },
    ClipOval {
        rect: Rect,
        coverage: ClipCoverage,
    },
    ClipRSuperellipse {
        shape: RSuperellipse,
        path: Arc<Path>,
        coverage: ClipCoverage,
    },
    ClipPath {
        path: Arc<Path>,
        fill_rule: FillRule,
        coverage: ClipCoverage,
    },
    Opacity {
        alpha: f32,
    },
    ImageOpacity {
        alpha: f32,
    },
    Blur {
        blur: GaussianBlur,
        profile: crate::BlurProfile,
        tile_mode: crate::TileMode,
        sample_bounds: Option<Rect>,
    },
    Morphology {
        filter: Morphology,
    },
    ViewportStretch {
        axis: Axis,
        strength: f32,
        size: Size,
    },
    DropShadow {
        shadow: DropShadowEffect,
    },
    // Rare large payloads are shared with the commands that draw them, so
    // every layer slot stays small and a walk does not copy them.
    ColorFilter {
        filter: Arc<ColorFilter>,
    },
    Blend {
        mode: BlendMode,
    },
    ShaderMask {
        shader: Arc<Brush>,
        blend_mode: BlendMode,
        mask_size: Size,
        mask_transform: Arc<Transform>,
    },
    BackdropFilter {
        effect: Arc<BackdropEffect>,
        blend_mode: BlendMode,
        enabled: bool,
        /// Flutter's `BackdropKey`: the backdrop shared with other stages.
        backdrop_key: Option<BackdropKey>,
    },
    AnnotatedRegion {
        annotation: Annotation,
        sized: bool,
        size: Size,
    },
    Leader {
        link: LayerLink,
        size: Size,
        offset: Offset,
        publisher: PublisherIdentity,
    },
    Follower(FollowerLayer),
}

/// Retained configuration of a layer that tracks a [`LayerLink`] leader.
#[derive(Clone, Debug, PartialEq)]
pub struct FollowerLayer {
    pub link: LayerLink,
    pub show_when_unlinked: bool,
    pub offset: Offset,
    pub target_anchor: LayerAnchor,
    pub follower_anchor: LayerAnchor,
    pub size: Size,
}

/// Most layers have one or two children, which need no allocation here.
type LayerChildren = smallvec::SmallVec<[LayerId; 2]>;

#[derive(Debug)]
struct Layer {
    kind: LayerKind,
    children: LayerChildren,
    /// Whether [`LayerTree::partitioned`] holds a surface partition for
    /// this layer. Few layers of a scene ever carry one.
    partitioned: bool,
    generation: u64,
    /// Color filters used by image paints cannot extend past their source.
    color_filter_source_bounded: bool,
    /// The container listing this layer, so a change can reset the cull
    /// bounds of every layer above it.
    parent: Option<LayerId>,
    /// A duplicate child has multiple output spans but only one span index.
    repeated_in_parent: bool,
    /// Set during [`LayerTree::publish_annotations`] while this layer or one
    /// below it is annotated.
    leads_to_annotation: bool,
    /// Memoized local bounds of every picture in this subtree, used to cull
    /// whole subtrees during flattening.
    cull: Option<CullBounds>,
    /// The cull bounds of this layer's children in its own content space,
    /// kept while the children stand still: a container whose transform
    /// moves (a scrolled list) re-derives its bounds without revisiting
    /// them. Only lists of [`CHILD_INDEX_MIN`] children or more keep one.
    content: Option<Box<ContentCull>>,
    /// The flatten that first sees this layer's latest change or a change
    /// below it; see [`LayerTree::changed`].
    changed_at: u64,
    #[cfg(debug_assertions)]
    _allocation: incular_core::memory::allocations::ObjectLifetime,
}

/// Visual bounds keyed by the world transform, inherited clip, and walk.
/// Nested effects would otherwise walk the same descendants once per
/// enclosing effect when deriving their source bounds.
#[derive(Clone, Copy, Debug, Default)]
struct BoundsMemo {
    stamp: MemoStamp,
    world: Transform,
    clip: Option<Rect>,
    result: Option<Rect>,
}

// Effects query subtree generations and visual bounds independently. Keep
// each cache off ordinary layers and allocate only the pages it touches.
// Every access resolves the live layer first; successful removal clears
// both caches before that arena index can be reused.
const MEMO_PAGE_SLOTS: usize = u32::BITS as usize;

#[derive(Debug, Default)]
struct MemoPages<T>(RefCell<Vec<Option<Box<MemoPage<T>>>>>);

#[derive(Debug)]
struct MemoPage<T> {
    entries: [T; MEMO_PAGE_SLOTS],
    // One bit per slot, including cached empty bounds. Also lets removal
    // release an empty page without scanning it.
    used: u32,
}

impl<T: Copy + Default> MemoPages<T> {
    // Return a copy so a miss can descend recursively free of any borrow.
    fn get(&self, id: LayerId) -> Option<T> {
        let index = id.0.index() as usize;
        let pages = self.0.borrow();
        let page = pages.get(index / MEMO_PAGE_SLOTS)?.as_deref()?;
        let slot = index % MEMO_PAGE_SLOTS;
        (page.used & (1 << slot) != 0).then(|| page.entries[slot])
    }

    fn set(&self, id: LayerId, value: T) {
        let index = id.0.index() as usize;
        let mut pages = self.0.borrow_mut();
        let page_index = index / MEMO_PAGE_SLOTS;
        if page_index >= pages.len() {
            pages.resize_with(page_index + 1, || None);
        }
        let page = pages[page_index].get_or_insert_with(|| {
            Box::new(MemoPage {
                entries: [T::default(); MEMO_PAGE_SLOTS],
                used: 0,
            })
        });
        let slot = index % MEMO_PAGE_SLOTS;
        page.entries[slot] = value;
        page.used |= 1 << slot;
    }

    fn remove(&mut self, id: LayerId) {
        let index = id.0.index() as usize;
        if let Some(entry) = self.0.get_mut().get_mut(index / MEMO_PAGE_SLOTS)
            && let Some(page) = entry
        {
            page.used &= !(1 << (index % MEMO_PAGE_SLOTS));
            if page.used == 0 {
                *entry = None;
            }
        }
    }
}

/// When a subtree memo was computed: in which walk, and in which
/// structural flatten when that flatten keeps results across flattens
/// (zero otherwise). A kept entry stays valid while nothing below its layer
/// changes; see [`LayerTree::memo_valid`].
#[derive(Clone, Copy, Debug, Default)]
struct MemoStamp {
    pass: u64,
    flatten: u64,
}

/// Children at least this many enable [`ContentCull::order`]: below it, a
/// linear cull test per child is as cheap as the binary search.
const CHILD_INDEX_MIN: usize = 32;

/// See [`Layer::content`].
#[derive(Debug, Default)]
struct ContentCull {
    /// Whether the fields below describe the current children.
    valid: bool,
    /// Union of every child's cull bounds, in this layer's content space.
    summary: CullBounds,
    /// In a monotone list the children a clip reaches are one contiguous
    /// run. Its direction can be reversed (a reverse list or RTL row).
    order: Option<ListOrder>,
    /// Each child's cull bounds, in paint order, while `order` is set.
    children: Vec<Rect>,
    /// Per-list history, never shared by independent viewports.
    prediction: prefetch::Prediction,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ListOrder {
    axis: Axis,
    descending: bool,
}

impl ListOrder {
    fn detect(children: &[Rect]) -> Option<Self> {
        let first = *children.first()?;
        let last = *children.last()?;
        for axis in [Axis::Vertical, Axis::Horizontal] {
            let start = axis_extent(first, axis);
            let end = axis_extent(last, axis);
            // A horizontal strip usually has identical vertical bounds.
            // A constant axis tells us nothing about which edge is next.
            if start == end {
                continue;
            }
            let order = Self {
                axis,
                descending: end < start,
            };
            if children.windows(2).all(|pair| {
                let (a, b) = order.extent(pair[0]);
                let (c, d) = order.extent(pair[1]);
                a <= c && b <= d
            }) {
                return Some(order);
            }
        }
        None
    }

    /// Orient coordinates in increasing child order so the same two
    /// partition points work for either direction, without sorting rows.
    fn extent(self, rect: Rect) -> (f32, f32) {
        let (start, end) = axis_extent(rect, self.axis);
        if self.descending {
            (-end, -start)
        } else {
            (start, end)
        }
    }
}

fn axis_extent(rect: Rect, axis: Axis) -> (f32, f32) {
    match axis {
        Axis::Horizontal => (rect.origin.x, rect.origin.x + rect.size.width),
        Axis::Vertical => (rect.origin.y, rect.origin.y + rect.size.height),
    }
}

/// Grows `rect` by a few float ulps of its largest coordinate, so bounds
/// computed in a different order than an exact walk still contain it.
fn conservative(rect: Rect) -> Option<Rect> {
    let magnitude = [
        rect.origin.x,
        rect.origin.y,
        rect.origin.x + rect.size.width,
        rect.origin.y + rect.size.height,
    ]
    .into_iter()
    .fold(1_f32, |largest, value| largest.max(value.abs()));
    let margin = magnitude * (8. * f32::EPSILON);
    let size = Size::maybe_new(
        rect.size.width + 2. * margin,
        rect.size.height + 2. * margin,
    )?;
    let origin = Offset::new(rect.origin.x - margin, rect.origin.y - margin);
    (origin.x.is_finite() && origin.y.is_finite()).then(|| Rect::from_origin_size(origin, size))
}

/// Local-space bounds of the pictures under one layer. A layer with
/// cached bounds has known bounds on all of its descendants, so a
/// reset walks up only until it reaches a layer that is already unknown.
#[derive(Clone, Copy, Debug)]
struct CullBounds {
    /// The bounds, while `bounded`; see [`Self::bounds`]. Every layer keeps
    /// one of these, and an `Option` would widen it by a word.
    rect: Rect,
    bounded: bool,
    /// False when a partition, backdrop sample or follower still needs a walk.
    cullable: bool,
    /// A clip or effect fixes the subtree's placement in world coordinates.
    fixed_affine: bool,
}

impl CullBounds {
    fn new(bounds: Option<Rect>, cullable: bool, fixed_affine: bool) -> Self {
        Self {
            rect: bounds.unwrap_or_default(),
            bounded: bounds.is_some(),
            cullable,
            fixed_affine,
        }
    }

    /// `None` for a subtree that paints nothing.
    fn bounds(&self) -> Option<Rect> {
        self.bounded.then_some(self.rect)
    }
}

impl Default for CullBounds {
    fn default() -> Self {
        Self::new(None, true, false)
    }
}

/// Returns the current layer generation and advances the counter.
fn next_generation(counter: &mut u64) -> u64 {
    let generation = *counter;
    *counter = generation
        .checked_add(1)
        .expect("layer generation exhausted");
    generation
}

/// A retained layer recording sized for a renderer-independent image request.
/// Pixel rasterization and readback are owned by the renderer.
#[derive(Debug)]
pub struct LayerImageScene {
    display_list: DisplayList,
    width: u32,
    height: u32,
    pixel_ratio: f64,
    logical_size: Size,
}

impl PartialEq for LayerImageScene {
    fn eq(&self, other: &Self) -> bool {
        // A capture is an immutable recording. Do not compare its entire
        // command list when a paint descriptor reuses the same capture.
        std::ptr::eq(self, other)
    }
}

impl LayerImageScene {
    #[must_use]
    pub fn display_list(&self) -> &DisplayList {
        &self.display_list
    }

    #[must_use]
    pub const fn physical_size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    #[must_use]
    pub const fn pixel_ratio(&self) -> f64 {
        self.pixel_ratio
    }

    /// Unrounded source geometry, before allocation rounds to full pixels.
    #[must_use]
    pub const fn logical_size(&self) -> Size {
        self.logical_size
    }
}

/// Renderer-independent retained layer arena. Picture display lists are owned
/// once and scene flattening only emits a transient linear command stream.
/// This deliberately has no GPU resources or offscreen textures.
pub struct LayerTree {
    layers: Arena<Layer>,
    scope: Rc<()>,
    root: Option<LayerId>,
    diagnostics: CompositorDiagnostics,
    composition_observers: CompositionObservers,
    #[cfg(debug_assertions)]
    debug_creators: FastHashMap<LayerId, LayerDebugCreator>,
    flattened_pictures: Vec<FlattenedPicture>,
    /// The placements of a scene with slots, worked out when first read.
    placed_pictures: OnceCell<Vec<FlattenedPicture>>,
    annotation_scene: AnnotationScene,
    annotation_options: FastHashMap<LayerId, AnnotationSearchOptions>,
    next_generation: u64,
    /// The flatten walk in progress, which may read subtree memos; zero
    /// outside a walk, when the tree may change between any two reads.
    memo_pass: u64,
    bounds_memos: MemoPages<BoundsMemo>,
    generation_memos: MemoPages<(MemoStamp, u64)>,
    /// The last pass number handed out, so a memo never outlives its walk.
    memo_passes: u64,
    /// Live annotated-region layers, usually the app bar's alone. The
    /// per-frame annotation pass follows only the paths that lead to one.
    annotated: FastHashSet<LayerId>,
    /// Only scenes with linked targets need publication scratch.
    leader_layers: usize,
    /// The list a layer had before the current change, kept for its storage.
    previous_children: Vec<LayerId>,
    leader_pass: Option<Box<LeaderPass>>,
    /// Live follower layers. Where one lands depends on its leader, so
    /// every structural flatten walks the path to each again.
    followers: FastHashSet<LayerId>,
    /// Flutter's impossible self-dependency: a leader is inside a follower
    /// that needs this same link before it can paint its child.
    #[cfg(debug_assertions)]
    leader_inside_follower: bool,
    /// Two attached leaders still share one link at the end of this frame.
    #[cfg(debug_assertions)]
    duplicate_leader_link: bool,
    /// Whether any layer changed since the last [`Self::flatten`]. An
    /// unchanged scene hands out the published list without walking it.
    scene_dirty: bool,
    // Independent of draw commands: opacity and picture edits do not move
    // annotations; a translation carried entirely by a slot still does.
    annotations_dirty: bool,
    /// Sources that have been published at fractional opacity. Keep their
    /// cache during culling or a fade to zero, but retire it when the group
    /// becomes empty, is removed, or switches to direct painting at one.
    opacity_sources: FastHashSet<LayerId>,
    #[cfg(debug_assertions)]
    debug_disable_opacity_layers: bool,
    #[cfg(debug_assertions)]
    debug_disable_clip_layers: bool,
    recording_layer_image: bool,
    /// Live layers carrying a surface partition, with it; clearing them is
    /// free while there are none.
    partitioned: Vec<(LayerId, SurfacePartitionId)>,
    /// The partition markers the last [`Self::flatten`] recorded, ordered
    /// by layer. Hosts clear and reapply their markers every frame; only a
    /// set that differs from this one changes the scene.
    flattened_partitions: Vec<(u64, SurfacePartitionId)>,
    /// Reused buffer for the next partition markers before they are compared.
    partition_scratch: Vec<(u64, SurfacePartitionId)>,
    /// Whether a marker was set or cleared since the last flatten.
    partitions_touched: bool,
    /// Reusable child-id stack for recursive passes, so traversals borrow
    /// the tree mutably without cloning each layer's child list.
    child_stack: Vec<LayerId>,
    /// Pictures the current flatten culled near a clip; published with the
    /// scene as [`DisplayList::prefetch_pictures`].
    prefetch: Vec<crate::display_list::PrefetchPicture>,
    /// The published prefetch set, and the one published before it, which
    /// is rewritten once its readers let go; see [`Self::publish_prefetch`].
    prefetch_published: Option<Arc<[crate::display_list::PrefetchPicture]>>,
    prefetch_spare: Option<Arc<[crate::display_list::PrefetchPicture]>>,
    /// Retained flatten target, cleared and refilled each frame so its
    /// capacity is reused. Never shared, so recording never copies it.
    flatten_scratch: DisplayList,
    /// Last list handed out by [`Self::flatten`]. An unchanged scene returns
    /// a cheap shared clone of it instead of a fresh command buffer.
    flatten_published: DisplayList,
    /// Commands the last flatten recorded: the size of the next recording's
    /// buffer when it has to be allocated.
    flatten_len_hint: usize,
    /// Recently recorded layers, newest first. Generational IDs cannot keep
    /// a picture alive or resolve to a layer that reused its slot.
    /// The stage transform each resampled `Transform` or shader mask last
    /// flattened with, reused so an unchanged transform does not allocate.
    /// Only those rare layers have an entry; removal drops it.
    matrix_stages: FastHashMap<LayerId, Arc<Transform>>,
    /// The path each clip layer that needs one last resolved to. `LayerKind`
    /// describes requested behavior only; geometry updates and removal drop
    /// the resolved path. Clips a shape command can express have no entry.
    clip_paths: FastHashMap<LayerId, ResolvedClipPath>,
    /// Inside a rotated filter, recording uses its raster axes. Published
    /// leader links stay in world space, independently of that paint pass.
    raster_to_world: Option<Transform>,
    /// What a picture holds until its first recording, which many never get.
    empty_picture: Arc<DisplayList>,
    recent_pictures: [Option<LayerId>; 4],
    /// Layers whose translation or opacity moves through the scene's
    /// slot table instead of a new recording.
    slots: slots::Slots,
    /// Where the last flatten put each layer, so the next copies the
    /// unchanged ones.
    reuse: reuse::FlattenReuse,
    /// How many levels deep the recursive walks in progress are, all of them
    /// together: a flatten asks for cull bounds, generations and effect
    /// bounds from inside its own walk.
    walk_depth: Cell<u32>,
}
/// Levels of recursive walks between two looks at the stack. Reading the
/// limit at every level would show up in a flatten. Four levels take about
/// 70 KiB in a debug build and a few in release, out of the 128 KiB that
/// [`stack_is_short`] keeps free.
const STACK_CHECK_LEVELS: u32 = 4;
impl Default for LayerTree {
    fn default() -> Self {
        Self::new()
    }
}
impl LayerTree {
    #[must_use]
    pub fn new() -> Self {
        Self {
            layers: Arena::new(),
            scope: Rc::new(()),
            root: None,
            diagnostics: CompositorDiagnostics::default(),
            composition_observers: CompositionObservers::default(),
            #[cfg(debug_assertions)]
            debug_creators: FastHashMap::default(),
            flattened_pictures: Vec::new(),
            placed_pictures: OnceCell::new(),
            annotation_scene: AnnotationScene::default(),
            annotation_options: FastHashMap::default(),
            next_generation: 1,
            memo_pass: 0,
            bounds_memos: MemoPages::default(),
            generation_memos: MemoPages::default(),
            memo_passes: 0,
            annotated: FastHashSet::default(),
            leader_layers: 0,
            previous_children: Vec::new(),
            leader_pass: None,
            followers: FastHashSet::default(),
            #[cfg(debug_assertions)]
            leader_inside_follower: false,
            #[cfg(debug_assertions)]
            duplicate_leader_link: false,
            scene_dirty: true,
            annotations_dirty: true,
            opacity_sources: FastHashSet::default(),
            #[cfg(debug_assertions)]
            debug_disable_opacity_layers: false,
            #[cfg(debug_assertions)]
            debug_disable_clip_layers: false,
            recording_layer_image: false,
            partitioned: Vec::new(),
            flattened_partitions: Vec::new(),
            partition_scratch: Vec::new(),
            partitions_touched: false,
            child_stack: Vec::new(),
            prefetch: Vec::new(),
            prefetch_published: None,
            prefetch_spare: None,
            flatten_scratch: DisplayList::new(),
            flatten_published: DisplayList::new(),
            flatten_len_hint: 0,
            matrix_stages: FastHashMap::default(),
            clip_paths: FastHashMap::default(),
            raster_to_world: None,
            empty_picture: Arc::new(DisplayList::new()),
            recent_pictures: [None; 4],
            slots: slots::Slots::default(),
            reuse: reuse::FlattenReuse::default(),
            walk_depth: Cell::new(0),
        }
    }
    /// Whether a recursive walk must continue on a new stack segment before
    /// it goes deeper. Every function here that calls itself for a layer's
    /// children asks this first, starting over through [`Self::regrow`] or
    /// [`Self::regrow_mut`] if so, and counts its level with
    /// [`Self::descend`] around those calls; no depth of layers then
    /// overflows the stack. Starting over keeps the walk itself compiled
    /// once, with nothing but this test in its way. Walks of a whole scene
    /// also check at their root: see [`incular_core::recursion`].
    #[inline(always)]
    fn stack_is_due(&self) -> bool {
        self.walk_depth.get() % STACK_CHECK_LEVELS == STACK_CHECK_LEVELS - 1 && stack_is_short()
    }
    /// Counts one more level and returns the count to [`Self::ascend`] to.
    #[inline(always)]
    fn descend(&self) -> u32 {
        let depth = self.walk_depth.get();
        self.walk_depth.set(depth + 1);
        depth
    }
    #[inline(always)]
    fn ascend(&self, depth: u32) {
        self.walk_depth.set(depth);
    }
    /// Starts a level over on a new stack segment. The segment counts as a
    /// level, so the level does not ask again even where a segment's limit
    /// stays unknown.
    #[cold]
    #[inline(never)]
    fn regrow<R>(&self, walk: impl FnOnce() -> R) -> R {
        let depth = self.descend();
        let result = with_new_stack_segment(walk);
        self.ascend(depth);
        result
    }
    /// [`Self::regrow`] for walks that change the tree.
    #[cold]
    #[inline(never)]
    fn regrow_mut<R>(&mut self, walk: impl FnOnce(&mut Self) -> R) -> R {
        let depth = self.descend();
        let result = with_new_stack_segment(|| walk(self));
        self.ascend(depth);
        result
    }
    /// Whether diagnostic scene publication bypasses fractional opacity.
    /// Release builds always return false.
    #[must_use]
    pub fn debug_disable_opacity_layers(&self) -> bool {
        #[cfg(debug_assertions)]
        return self.debug_disable_opacity_layers;
        #[cfg(not(debug_assertions))]
        false
    }

    fn invalidate_scene(&mut self) {
        self.forget_repaints();
        self.scene_dirty = true;
        self.annotations_dirty = true;
    }

    fn publish_annotations(&mut self) {
        // A visual change such as a leader fading out completely moves the
        // followers of its link, and the annotations inside them.
        if !self.annotations_dirty && self.followers.is_empty() {
            return;
        }
        let mut annotations = std::mem::take(&mut self.annotation_scene);
        annotations.clear();
        if !self.annotated.is_empty()
            && let Some(root) = self.root
        {
            self.diagnostics.annotation_passes += 1;
            self.mark_annotation_paths(true);
            self.diagnostics.annotation_visits +=
                annotations.collect(self, root, Transform::IDENTITY);
            self.mark_annotation_paths(false);
        }
        self.annotation_scene = annotations;
        self.annotations_dirty = false;
    }

    /// Sets [`Layer::leads_to_annotation`] on every annotated layer and the
    /// layers above it. Each walk up ends where an earlier one has passed.
    fn mark_annotation_paths(&mut self, leads: bool) {
        for &id in &self.annotated {
            let mut current = Some(id);
            while let Some(layer) = current.and_then(|id| self.layers.get_mut(id.0))
                && layer.leads_to_annotation != leads
            {
                layer.leads_to_annotation = leads;
                current = layer.parent;
            }
        }
    }

    /// Makes the next flatten walk every layer instead of copying what the
    /// last flatten recorded, in debug and release builds alike: the full
    /// walk that tests compare copied scenes against.
    #[doc(hidden)]
    pub fn forget_flatten_reuse(&mut self) {
        self.invalidate_scene();
        self.forget_flatten_spans();
    }

    /// Bypasses translucent opacity groups when publishing a debug scene,
    /// preserving child placement, clips and completely hidden widgets.
    /// Returns whether publication changed; release builds have no override.
    pub fn set_debug_disable_opacity_layers(&mut self, disabled: bool) -> bool {
        #[cfg(debug_assertions)]
        {
            if self.debug_disable_opacity_layers != disabled {
                self.debug_disable_opacity_layers = disabled;
                self.scene_dirty = true;
                self.forget_flatten_spans();
                return true;
            }
        }
        #[cfg(not(debug_assertions))]
        let _ = disabled;
        false
    }

    /// Whether scene publication bypasses retained clip layers.
    /// Inline canvas clips and hit testing keep their ordinary geometry.
    #[must_use]
    pub fn debug_disable_clip_layers(&self) -> bool {
        #[cfg(debug_assertions)]
        return self.debug_disable_clip_layers;
        #[cfg(not(debug_assertions))]
        false
    }

    /// Changes only presentation of retained clips in debug builds.
    pub fn set_debug_disable_clip_layers(&mut self, disabled: bool) -> bool {
        #[cfg(debug_assertions)]
        {
            if self.debug_disable_clip_layers != disabled {
                self.debug_disable_clip_layers = disabled;
                // An enclosing isolated effect must refresh its source even
                // when removing a nonrectangular clip leaves its bounds equal.
                for (_, layer) in self.layers.iter_mut() {
                    if matches!(
                        layer.kind,
                        LayerKind::ClipRect { .. }
                            | LayerKind::ClipRRect { .. }
                            | LayerKind::ClipOval { .. }
                            | LayerKind::ClipRSuperellipse { .. }
                            | LayerKind::ClipPath { .. }
                    ) {
                        layer.generation = next_generation(&mut self.next_generation);
                    }
                }
                self.scene_dirty = true;
                self.forget_flatten_spans();
                return true;
            }
        }
        #[cfg(not(debug_assertions))]
        let _ = disabled;
        false
    }

    #[must_use]
    pub fn diagnostics(&self) -> CompositorDiagnostics {
        self.diagnostics
    }
    #[must_use]
    pub fn root(&self) -> Option<LayerId> {
        self.root
    }
    /// Placement published for this scene, independent of other roots
    /// that happen to use the same link value.
    #[doc(hidden)]
    #[must_use]
    pub fn leader_placement(&self, link: &LayerLink) -> Option<(Transform, Size)> {
        link.placement_in(&self.scope)
    }
    /// Read-only view of one layer's kind and ordered children, for
    /// diagnostics and inspection tooling.
    #[must_use]
    pub fn layer(&self, id: LayerId) -> Option<(&LayerKind, &[LayerId])> {
        self.layers
            .get(id.0)
            .map(|layer| (&layer.kind, layer.children.as_slice()))
    }
    /// The retained widget that created this compositing layer, when it
    /// was built with widget diagnostics. Manually created or stale layers
    /// have no registered creator.
    #[must_use]
    pub fn debug_creator(&self, layer: LayerId) -> Option<LayerDebugCreator> {
        #[cfg(debug_assertions)]
        return self.debug_creators.get(&layer).copied();
        #[cfg(not(debug_assertions))]
        {
            let _ = layer;
            None
        }
    }

    /// Registers metadata without invalidating the composed scene.
    #[doc(hidden)]
    pub fn set_debug_creator(&mut self, layer: LayerId, creator: LayerDebugCreator) {
        #[cfg(debug_assertions)]
        if self.layers.contains(layer.0) {
            self.debug_creators.insert(layer, creator);
        }
        #[cfg(not(debug_assertions))]
        let _ = (layer, creator);
    }

    /// Observes composition of a live layer. The observer is notified on
    /// scene publication even when the previous command buffer is reused.
    #[must_use]
    pub fn add_composition_callback(
        &mut self,
        layer: LayerId,
        callback: impl Fn(LayerId) + 'static,
    ) -> Option<CompositionCallbackSubscription> {
        self.layers
            .contains(layer.0)
            .then(|| self.composition_observers.add(layer, callback))
    }

    /// Observes composition with Flutter's explicitly removed lifetime.
    /// Unlike the RAII subscription, dropping the remover leaves the
    /// callback registered for the lifetime of the layer.
    #[must_use]
    pub fn add_flutter_composition_callback(
        &mut self,
        layer: LayerId,
        callback: impl Fn(LayerId) + 'static,
    ) -> Option<FlutterCompositionCallbackRemover> {
        self.layers
            .contains(layer.0)
            .then(|| self.composition_observers.add_flutter(layer, callback))
    }

    /// Whether a layer or any live descendant has an active observer.
    #[must_use]
    pub fn subtree_has_composition_callbacks(&self, root: LayerId) -> bool {
        self.layers.contains(root.0)
            && self
                .composition_observers
                .observed_layers()
                .any(|observed| self.layer_path_contains(observed, root))
    }

    fn layer_path_contains(&self, layer: LayerId, ancestor: LayerId) -> bool {
        let mut current = Some(layer);
        for _ in 0..=self.diagnostics.layers {
            let Some(layer) = current else {
                return false;
            };
            if layer == ancestor {
                return true;
            }
            current = self.layers.get(layer.0).and_then(|layer| layer.parent);
        }
        false
    }

    fn actually_attached(&self, layer: LayerId) -> bool {
        self.root
            .is_some_and(|root| self.layer_path_contains(layer, root))
    }

    fn fire_composition_callbacks(&mut self) {
        if let Some(root) = self.root {
            self.notify_composition_subtree(root, false);
        }
    }

    fn notify_composition_subtree(&mut self, root: LayerId, children_first: bool) {
        if !self.composition_observers.prune() {
            return;
        }
        // Mark only ancestors of active observers. Most retained branches
        // have no callbacks and need not be visited on a clean frame.
        let mut observed_paths = std::collections::HashSet::new();
        for layer in self.composition_observers.observed_layers() {
            let mut current = Some(layer);
            while let Some(id) = current
                && observed_paths.insert(id)
            {
                current = self.layers.get(id.0).and_then(|layer| layer.parent);
            }
        }
        let mut pending = vec![(root, false)];
        while let Some((id, after_children)) = pending.pop() {
            if after_children {
                self.composition_observers.notify(id);
                continue;
            }
            if !observed_paths.remove(&id) {
                continue;
            }
            if children_first {
                pending.push((id, true));
            } else {
                self.composition_observers.notify(id);
            }
            if let Some(layer) = self.layers.get(id.0) {
                pending.extend(
                    layer
                        .children
                        .iter()
                        .rev()
                        .copied()
                        .filter(|child| observed_paths.contains(child))
                        .map(|child| (child, false)),
                );
            }
        }
    }

    /// Visits retained descendants in depth-first paint order, excluding
    /// the starting layer. Removed handles and their branches are skipped.
    #[must_use]
    pub fn depth_first_children(&self, root: LayerId) -> Vec<LayerId> {
        let Some(parent) = self.layers.get(root.0) else {
            return Vec::new();
        };
        let mut pending: Vec<_> = parent.children.iter().rev().copied().collect();
        let mut seen = std::collections::HashSet::from([root]);
        let mut descendants = Vec::new();
        while let Some(id) = pending.pop() {
            if let Some(layer) = self.layers.get(id.0)
                && seen.insert(id)
            {
                descendants.push(id);
                pending.extend(layer.children.iter().rev().copied());
            }
        }
        descendants
    }

    /// Describes this layer's own clip in local coordinates. Like Flutter,
    /// a path reports its control bounds, not its tighter culling bounds.
    #[must_use]
    pub fn describe_clip_bounds(&self, id: LayerId) -> Option<Rect> {
        match &self.layers.get(id.0)?.kind {
            LayerKind::ClipRect { rect, .. } | LayerKind::ClipOval { rect, .. } => Some(*rect),
            LayerKind::ClipRRect { rrect, .. } => Some(rrect.rect),
            LayerKind::ClipRSuperellipse { shape, .. } => Some(shape.rect),
            LayerKind::ClipPath { path, .. } => Some(path.bounds().unwrap_or_default()),
            _ => None,
        }
    }

    #[doc(hidden)]
    #[must_use]
    pub fn contains(&self, id: LayerId) -> bool {
        self.layers.contains(id.0)
    }
    pub fn set_root(&mut self, root: LayerId) {
        if self.root == Some(root) {
            return;
        }
        self.invalidate_scene();
        self.forget_leader_order();
        if let Some(previous) = self.root.replace(root)
            && self.leader_layers != 0
        {
            self.clear_detached_leader_links(previous);
        }
    }

    /// Detaches the scene root without destroying its retained layers.
    ///
    /// Observers see the detachment once, children before their parent.
    /// Attaching the root again does not notify until scene publication.
    pub fn detach_root(&mut self) -> Option<LayerId> {
        let root = self.root.take()?;
        self.invalidate_scene();
        if self.leader_layers != 0 {
            self.clear_detached_leader_links(root);
        }
        self.notify_composition_subtree(root, true);
        Some(root)
    }

    /// Returns the retained scene's conservative world-space visual bounds
    /// after compositor transforms, rectangular clipping, blur support, and
    /// drop-shadow support have been applied.
    ///
    /// This is renderer-independent geometry. It is useful to embedders that
    /// need to size a native host around retained content without inspecting
    /// widget types or GPU commands.
    #[must_use]
    pub fn scene_bounds(&self) -> Option<Rect> {
        self.root
            .and_then(|root| self.visual_subtree_bounds(root, Transform::IDENTITY, None))
    }
    pub fn create_picture(&mut self, display_list: DisplayList, bounds: Rect) -> LayerId {
        let display_list = if display_list.is_untouched() {
            Arc::clone(&self.empty_picture)
        } else {
            Arc::new(display_list.into_nested())
        };
        self.insert(LayerKind::Picture {
            display_list,
            bounds,
        })
    }
    pub(crate) fn is_painting_container(&self, id: LayerId) -> bool {
        self.layers
            .get(id.0)
            .is_some_and(|layer| !matches!(layer.kind, LayerKind::Picture { .. }))
    }

    pub(crate) fn append_recording_picture(&mut self, container: LayerId, bounds: Rect) -> LayerId {
        debug_assert!(self.is_painting_container(container));
        let picture = self.create_picture(DisplayList::new(), bounds);
        self.layers.get_mut(picture.0).expect("new picture").parent = Some(container);
        let parent = self
            .layers
            .get_mut(container.0)
            .expect("validated container");
        parent.children.push(picture);
        parent.generation = next_generation(&mut self.next_generation);
        self.changed(container);
        self.reset_children_cull_bounds(container);
        picture
    }

    pub(crate) fn discard_recording_picture(&mut self, container: LayerId, picture: LayerId) {
        let parent = self
            .layers
            .get_mut(container.0)
            .expect("validated container");
        // The context owns the tree's only mutable borrow for this recording.
        debug_assert_eq!(parent.children.last(), Some(&picture));
        parent.children.pop();
        parent.generation = next_generation(&mut self.next_generation);
        self.changed(container);
        self.remove(picture);
    }

    pub(crate) fn set_recording_picture_hints(
        &mut self,
        picture: LayerId,
        hints: crate::PictureCacheHints,
    ) {
        let LayerKind::Picture { display_list, .. } =
            &mut self.layers.get_mut(picture.0).expect("active picture").kind
        else {
            unreachable!("active recording owns a picture");
        };
        // The tentative picture has not been flattened or published.
        Arc::make_mut(display_list).set_picture_cache_hints(hints);
    }

    /// The cache policy of a live picture, not of surrounding siblings.
    #[must_use]
    pub fn picture_cache_hints(&self, id: LayerId) -> Option<crate::PictureCacheHints> {
        let LayerKind::Picture { display_list, .. } = &self.layers.get(id.0)?.kind else {
            return None;
        };
        Some(display_list.picture_cache_hints())
    }

    /// Creates a retained layer that composites its child plane in
    /// perspective. A projection that crosses the camera horizon needs
    /// an enclosing finite clip; otherwise it has no finite layer bounds.
    pub fn create_projective_transform(&mut self, matrix: Matrix4) -> LayerId {
        self.insert(LayerKind::ProjectiveTransform {
            matrix: Arc::new(matrix),
            pieces: None,
        })
    }

    /// Changes the destination projection without invalidating its
    /// isolated source texture when the source itself has not changed.
    pub fn update_projective_transform(&mut self, id: LayerId, matrix: Matrix4) -> bool {
        let Some(layer) = self.layers.get_mut(id.0) else {
            return false;
        };
        let LayerKind::ProjectiveTransform {
            matrix: current, ..
        } = &mut layer.kind
        else {
            return false;
        };
        if **current == matrix {
            return false;
        }
        *current = Arc::new(matrix);
        layer.generation = next_generation(&mut self.next_generation);
        self.changed(id);
        self.diagnostics.transform_updates += 1;
        self.reset_cull_bounds(id);
        true
    }

    /// Configures a clipped alternate placement of the same source.
    pub fn update_projective_pieces(
        &mut self,
        id: LayerId,
        pieces: Option<ProjectivePieces>,
    ) -> bool {
        let Some(layer) = self.layers.get_mut(id.0) else {
            return false;
        };
        let LayerKind::ProjectiveTransform {
            pieces: current, ..
        } = &mut layer.kind
        else {
            return false;
        };
        if current.as_deref() == pieces.as_ref() {
            return false;
        }
        *current = pieces.map(Arc::new);
        layer.generation = next_generation(&mut self.next_generation);
        self.changed(id);
        self.reset_cull_bounds(id);
        true
    }

    /// Isolates one opacity pass for the primary projections of its
    /// direct projective children. Their alternate bands are painted last.
    pub fn create_projective_band_group(&mut self, alpha: f32, viewport: Rect) -> LayerId {
        self.insert(LayerKind::ProjectiveBandGroup {
            alpha: normalize_opacity(alpha),
            viewport,
        })
    }

    pub fn update_projective_band_group(
        &mut self,
        id: LayerId,
        alpha: f32,
        viewport: Rect,
    ) -> bool {
        let Some(layer) = self.layers.get_mut(id.0) else {
            return false;
        };
        let LayerKind::ProjectiveBandGroup {
            alpha: current,
            viewport: extent,
        } = &mut layer.kind
        else {
            return false;
        };
        let alpha = normalize_opacity(alpha);
        if *current == alpha && *extent == viewport {
            return false;
        }
        *current = alpha;
        *extent = viewport;
        layer.generation = next_generation(&mut self.next_generation);
        self.changed(id);
        self.reset_cull_bounds(id);
        true
    }

    pub fn create_transform(&mut self, transform: Transform) -> LayerId {
        self.insert(LayerKind::Transform {
            transform,
            sampling: None,
        })
    }
    pub fn create_clip_rect(&mut self, rect: Rect) -> LayerId {
        self.create_clip_rect_with_coverage(rect, ClipCoverage::HardEdge)
    }
    /// Creates an axis-aligned clip with explicit edge coverage.
    pub fn create_clip_rect_with_coverage(
        &mut self,
        rect: Rect,
        coverage: ClipCoverage,
    ) -> LayerId {
        self.insert(LayerKind::ClipRect { rect, coverage })
    }
    /// Creates a rounded-rectangle clip stage in local space; the world
    /// shape resolves at flatten time like [`Self::create_clip_rect`].
    pub fn create_clip_rrect(&mut self, rrect: RRect) -> LayerId {
        self.create_clip_rrect_with_coverage(rrect, ClipCoverage::AntiAlias)
    }
    pub fn create_clip_rrect_with_coverage(
        &mut self,
        rrect: RRect,
        coverage: ClipCoverage,
    ) -> LayerId {
        self.insert(LayerKind::ClipRRect { rrect, coverage })
    }
    /// Creates an oval clip stage in local space; the world shape resolves
    /// at flatten time like [`Self::create_clip_rect`].
    pub fn create_clip_oval(&mut self, rect: Rect) -> LayerId {
        self.create_clip_oval_with_coverage(rect, ClipCoverage::HardEdge)
    }
    /// Creates an oval with explicit edge coverage.
    pub fn create_clip_oval_with_coverage(
        &mut self,
        rect: Rect,
        coverage: ClipCoverage,
    ) -> LayerId {
        self.insert(LayerKind::ClipOval { rect, coverage })
    }
    /// Creates a path clip stage in local space; the world shape resolves
    /// at flatten time like [`Self::create_clip_rect`].
    pub fn create_clip_path(&mut self, path: Arc<Path>, fill_rule: FillRule) -> LayerId {
        self.create_clip_path_with_coverage(path, fill_rule, ClipCoverage::AntiAlias)
    }
    /// Creates a path clip and records the requested edge coverage.
    pub fn create_clip_path_with_coverage(
        &mut self,
        path: Arc<Path>,
        fill_rule: FillRule,
        coverage: ClipCoverage,
    ) -> LayerId {
        self.insert(LayerKind::ClipPath {
            path,
            fill_rule,
            coverage,
        })
    }
    /// Creates a rounded superellipse clip using Flutter's default
    /// antialiased edge. The native renderer expresses its contour as a path.
    pub fn create_clip_rsuperellipse(&mut self, rect: Rect, radii: crate::CornerRadii) -> LayerId {
        self.create_clip_rsuperellipse_with_coverage(rect, radii, ClipCoverage::AntiAlias)
    }

    /// Creates a rounded superellipse clip with explicit edge coverage.
    pub fn create_clip_rsuperellipse_with_coverage(
        &mut self,
        rect: Rect,
        radii: crate::CornerRadii,
        coverage: ClipCoverage,
    ) -> LayerId {
        self.create_clip_rsuperellipse_shape(RSuperellipse::circular(rect, radii), coverage)
    }

    /// Creates a rounded-superellipse clip with independent per-axis corners.
    pub fn create_clip_rsuperellipse_shape(
        &mut self,
        shape: RSuperellipse,
        coverage: ClipCoverage,
    ) -> LayerId {
        self.insert(LayerKind::ClipRSuperellipse {
            shape,
            path: Arc::new(shape.to_path()),
            coverage,
        })
    }

    /// Replaces the geometry without changing the rounded-superellipse clip's identity.
    pub fn update_clip_rsuperellipse(&mut self, id: LayerId, shape: RSuperellipse) -> bool {
        let Some((LayerKind::ClipRSuperellipse { coverage, .. }, _)) = self.layer(id) else {
            return false;
        };
        self.update_clip_geometry(id, LayerClipGeometry::RSuperellipse(shape), *coverage)
    }

    /// Changes edge coverage without recreating the clip or its contour.
    pub fn update_clip_rsuperellipse_coverage(
        &mut self,
        id: LayerId,
        coverage: ClipCoverage,
    ) -> bool {
        let Some((LayerKind::ClipRSuperellipse { shape, .. }, _)) = self.layer(id) else {
            return false;
        };
        self.update_clip_geometry(id, LayerClipGeometry::RSuperellipse(*shape), coverage)
    }

    /// Creates an isolated compositor group. Alpha is normalized at the
    /// renderer-neutral boundary so every backend observes identical values.
    pub fn create_opacity(&mut self, alpha: f32) -> LayerId {
        self.insert(LayerKind::Opacity {
            alpha: normalize_opacity(alpha),
        })
    }
    /// Creates an image-paint alpha stage, distinct from a group fade.
    pub fn create_image_opacity(&mut self, alpha: f32) -> LayerId {
        self.insert(LayerKind::ImageOpacity {
            alpha: normalize_opacity(alpha),
        })
    }

    /// Creates an isolated Gaussian-filtered compositor group.
    pub fn create_blur(&mut self, blur: GaussianBlur) -> LayerId {
        self.create_blur_with_profile(blur, crate::BlurProfile::Gaussian)
    }

    /// Creates a blur with a specified coverage or image kernel.
    pub fn create_blur_with_profile(
        &mut self,
        blur: GaussianBlur,
        profile: crate::BlurProfile,
    ) -> LayerId {
        self.insert(LayerKind::Blur {
            blur: GaussianBlur::new(blur.sigma_x, blur.sigma_y),
            profile,
            tile_mode: crate::TileMode::Decal,
            sample_bounds: None,
        })
    }
    /// Creates an isolated dilation or erosion group.
    pub fn create_morphology(&mut self, filter: Morphology) -> LayerId {
        self.insert(LayerKind::Morphology {
            filter: Morphology::new(filter.op, filter.radius_x, filter.radius_y),
        })
    }
    /// Creates a nonlinear viewport stretch, initially without a layout size.
    pub fn create_viewport_stretch(&mut self, axis: Axis, strength: f32) -> LayerId {
        self.insert(LayerKind::ViewportStretch {
            axis,
            strength: finite_or_zero(strength).clamp(-1., 1.),
            size: Size::ZERO,
        })
    }

    /// Creates an isolated arbitrary-subtree drop-shadow compositor group.
    pub fn create_drop_shadow(&mut self, shadow: DropShadowEffect) -> LayerId {
        self.insert(LayerKind::DropShadow {
            shadow: DropShadowEffect::asymmetric(
                shadow.offset,
                shadow.sigma_x,
                shadow.sigma_y,
                shadow.color,
            )
            .glyph_clear_mask(shadow.glyph_clear_mask)
            .shadow_only(shadow.shadow_only),
        })
    }
    /// Creates an isolated color-matrix stage. Matrix changes are compositor
    /// updates and deliberately do not change the source generation.
    pub fn create_color_filter(&mut self, filter: ColorFilter) -> LayerId {
        self.insert(LayerKind::ColorFilter {
            filter: Arc::new(filter),
        })
    }
    /// A source-bounded filter runs on each image draw before geometric
    /// coverage. Other commands are untouched. Otherwise the filter treats
    /// all children as a single isolated source.
    pub fn create_color_filter_with_bounds(
        &mut self,
        filter: ColorFilter,
        source_bounded: bool,
    ) -> LayerId {
        let layer = self.create_color_filter(filter);
        if source_bounded {
            self.set_color_filter_source_bounded(layer, true);
        }
        layer
    }
    /// Creates a retained blend group whose source remains cached when only
    /// the discrete blend mode changes.
    pub fn create_blend(&mut self, mode: BlendMode) -> LayerId {
        self.insert(LayerKind::Blend { mode })
    }
    /// Creates an isolated shader-mask stage. The callback is evaluated by
    /// the retained widget during paint; this layer only owns the resolved,
    /// renderer-neutral shader description and its local coordinate space.
    /// The supplied mask transform is relative to the layer.
    pub fn create_shader_mask(
        &mut self,
        shader: Brush,
        blend_mode: BlendMode,
        mask_size: Size,
        mask_transform: Transform,
    ) -> LayerId {
        self.insert(LayerKind::ShaderMask {
            shader: Arc::new(shader),
            blend_mode,
            mask_size,
            mask_transform: Arc::new(mask_transform),
        })
    }
    /// Creates a backdrop-filter stage. Unlike [`Self::create_blur`], this
    /// stage samples the already painted destination before its child is
    /// composited.
    pub fn create_backdrop_filter(
        &mut self,
        blur: GaussianBlur,
        blend_mode: BlendMode,
        enabled: bool,
    ) -> LayerId {
        self.insert(LayerKind::BackdropFilter {
            effect: Arc::new(GaussianBlur::new(blur.sigma_x, blur.sigma_y).into()),
            blend_mode,
            enabled,
            backdrop_key: None,
        })
    }
    /// Sets the matrix a backdrop-filter stage transforms its backdrop by
    /// (Flutter `ImageFilter.matrix`), or clears it for the blur.
    pub fn update_backdrop_matrix(&mut self, id: LayerId, matrix: Option<Transform>) -> bool {
        let Some(layer) = self.layers.get_mut(id.0) else {
            return false;
        };
        let LayerKind::BackdropFilter { effect, .. } = &mut layer.kind else {
            return false;
        };
        if effect.matrix == matrix {
            return false;
        }
        Arc::make_mut(effect).matrix = matrix;
        layer.generation = next_generation(&mut self.next_generation);
        self.visual_changed(id);
        true
    }
    /// Sets the general filter (Flutter `ImageFilter`: a colour filter or a
    /// composition) a backdrop-filter stage applies instead of its blur and
    /// matrix, or clears it.
    pub fn update_backdrop_image_filter(
        &mut self,
        id: LayerId,
        filter: Option<ImageFilter>,
    ) -> bool {
        self.set_backdrop_image_filter(id, filter)
    }

    /// Sets the same filter held by a retained widget or render description.
    pub fn update_shared_backdrop_image_filter(
        &mut self,
        id: LayerId,
        filter: Option<Arc<ImageFilter>>,
    ) -> bool {
        self.set_backdrop_image_filter(id, filter)
    }

    fn set_backdrop_image_filter<T: std::borrow::Borrow<ImageFilter> + Into<Arc<ImageFilter>>>(
        &mut self,
        id: LayerId,
        filter: Option<T>,
    ) -> bool {
        let Some(layer) = self.layers.get_mut(id.0) else {
            return false;
        };
        let LayerKind::BackdropFilter { effect, .. } = &mut layer.kind else {
            return false;
        };
        if effect.image_filter.as_deref() == filter.as_ref().map(std::borrow::Borrow::borrow) {
            return false;
        }
        Arc::make_mut(effect).image_filter = filter.map(Into::into);
        layer.generation = next_generation(&mut self.next_generation);
        self.visual_changed(id);
        true
    }
    /// Sets the backdrop a backdrop-filter stage shares with others
    /// (Flutter `BackdropKey`), or clears it.
    pub fn update_backdrop_key(&mut self, id: LayerId, key: Option<BackdropKey>) -> bool {
        let Some(layer) = self.layers.get_mut(id.0) else {
            return false;
        };
        let LayerKind::BackdropFilter {
            backdrop_key: current,
            ..
        } = &mut layer.kind
        else {
            return false;
        };
        if *current == key {
            return false;
        }
        *current = key;
        layer.generation = next_generation(&mut self.next_generation);
        self.visual_changed(id);
        true
    }
    pub fn create_annotated_region(
        &mut self,
        annotation: Annotation,
        sized: bool,
        size: Size,
    ) -> LayerId {
        self.insert(LayerKind::AnnotatedRegion {
            annotation,
            sized,
            size,
        })
    }
    /// Sets a layer's annotation-only offset and opacity. Ordinary animated
    /// placement still uses a transform layer. Returns false for an invalid
    /// layer or an unchanged configuration.
    pub fn set_annotation_search_options(
        &mut self,
        id: LayerId,
        options: AnnotationSearchOptions,
    ) -> bool {
        if !self
            .layers
            .get(id.0)
            .is_some_and(|layer| matches!(layer.kind, LayerKind::AnnotatedRegion { .. }))
            || self
                .annotation_options
                .get(&id)
                .copied()
                .unwrap_or_default()
                == options
        {
            return false;
        }
        if options == AnnotationSearchOptions::default() {
            self.annotation_options.remove(&id);
        } else {
            self.annotation_options.insert(id, options);
        }
        self.changed(id);
        true
    }

    pub fn create_leader(&mut self, link: LayerLink, size: Size) -> LayerId {
        self.create_leader_at(link, size, Offset::ZERO)
    }

    /// Creates a leader whose children and linked followers inherit a
    /// local translation in this layer's parent coordinate system.
    pub fn create_leader_at(&mut self, link: LayerLink, size: Size, offset: Offset) -> LayerId {
        self.insert(LayerKind::Leader {
            link,
            size,
            offset,
            publisher: PublisherIdentity::new(),
        })
    }
    pub fn create_follower(&mut self, follower: FollowerLayer) -> LayerId {
        let id = self.insert(LayerKind::Follower(follower));
        self.followers.insert(id);
        id
    }
    fn insert(&mut self, kind: LayerKind) -> LayerId {
        let annotated = matches!(kind, LayerKind::AnnotatedRegion { .. });
        self.leader_layers += usize::from(matches!(kind, LayerKind::Leader { .. }));
        self.invalidate_scene();
        let generation = next_generation(&mut self.next_generation);
        let id = LayerId(self.layers.insert(Layer {
            kind,
            children: LayerChildren::new(),
            partitioned: false,
            generation,
            color_filter_source_bounded: false,
            parent: None,
            repeated_in_parent: false,
            leads_to_annotation: false,
            cull: None,
            content: None,
            changed_at: self.reuse.flattens,
            #[cfg(debug_assertions)]
            _allocation: incular_core::memory::allocations::ObjectLifetime::new(
                "rendering",
                "Layer",
            ),
        }));
        if annotated {
            self.annotated.insert(id);
        }
        assert_ne!(
            id.0.generation(),
            u32::MAX,
            "retained layer generation exhausted"
        );
        self.diagnostics.layers += 1;
        id
    }
    pub fn remove(&mut self, id: LayerId) {
        let clear_descendant_links = self.leader_layers != 0
            && self
                .layers
                .get(id.0)
                .is_some_and(|layer| !layer.children.is_empty())
            && self.actually_attached(id);
        if let Some(layer) = self.layers.remove(id.0) {
            self.bounds_memos.remove(id);
            self.generation_memos.remove(id);
            self.composition_observers.clear_layer(id);
            #[cfg(debug_assertions)]
            self.debug_creators.remove(&id);
            remove_rare(&mut self.matrix_stages, &id);
            remove_rare(&mut self.clip_paths, &id);
            remove_rare(&mut self.annotation_options, &id);
            self.slots.remove(id);
            self.invalidate_scene();
            // The published scene must stop holding what the layer shared
            // with it now, not at the next flatten. While the spans place
            // its commands, only those are blanked: the next flatten walks
            // the parent that may still list the layer, and every other
            // span stays, so a row leaving a list copies the rows that
            // remain. A layer under one removed before it went with it.
            let parent_gone = layer
                .parent
                .is_some_and(|parent| !self.layers.contains(parent.0));
            if !parent_gone {
                if self.blank_published(id, &layer.children) {
                    if let Some(parent) = layer.parent {
                        self.note_change(parent);
                    }
                } else {
                    self.flatten_published.clear();
                    self.forget_flatten_spans();
                }
            }
            // Removal still needed this layer's published span to blank its
            // commands. Release the slot only after that lookup.
            self.reuse.remove(id);
            if !self.followers.is_empty() {
                self.followers.remove(&id);
            }
            self.forget_leader_order();
            if matches!(layer.kind, LayerKind::AnnotatedRegion { .. }) {
                self.annotated.remove(&id);
            }
            self.leader_layers -= usize::from(matches!(layer.kind, LayerKind::Leader { .. }));
            // A removed leader stops resolving only when it owned the
            // publication: its shared link state would otherwise outlive it
            // and followers would track a ghost. A non-owner's removal must
            // not disturb the winner.
            if let LayerKind::Leader {
                link, publisher, ..
            } = &layer.kind
            {
                link.clear_if_owned_by(publisher);
                if self.leader_layers == 0 {
                    self.leader_pass = None;
                }
            }
            self.diagnostics.layers -= 1;
            if layer.partitioned {
                self.partitioned.retain(|(layer, _)| *layer != id);
                self.partitions_touched = true;
            }
            if let Some(parent) = layer.parent {
                self.reset_children_cull_bounds(parent);
            }
            if self.root == Some(id) {
                self.root = None;
            }
            if clear_descendant_links && self.leader_layers != 0 {
                for child in layer.children {
                    self.clear_detached_leader_links(child);
                }
            }
            // Children are pruned by their owners before removal in normal
            // widget unmounting; stale entries are ignored by flattening.
        }
    }
    /// Makes `children` the child list of `id`, in painter order.
    pub fn set_children(&mut self, id: LayerId, children: impl AsRef<[LayerId]>) {
        self.replace_children(id, children.as_ref());
    }

    fn replace_children(&mut self, id: LayerId, children: &[LayerId]) {
        if self
            .layers
            .get(id.0)
            .is_none_or(|layer| layer.children.as_slice() == children)
        {
            return;
        }
        let track_detachment = self.leader_layers != 0 || !self.composition_observers.is_empty();
        if !track_detachment && self.adopt_first_children(id, children) {
            return;
        }
        let parent_was_attached = track_detachment && self.actually_attached(id);
        let Some(layer) = self.layers.get_mut(id.0) else {
            return;
        };
        let mut previous = std::mem::take(&mut self.previous_children);
        previous.clear();
        previous.extend_from_slice(&layer.children);
        if children.len() <= layer.children.inline_size() {
            layer.children = LayerChildren::from_slice(children);
        } else {
            layer.children.clear();
            // Not `extend` alone: it rounds the capacity up.
            layer.children.reserve_exact(children.len());
            layer.children.extend_from_slice(children);
            if layer.children.capacity() > children.len() * 2 {
                layer.children.shrink_to_fit();
            }
        }
        layer.generation = next_generation(&mut self.next_generation);
        self.changed(id);
        self.forget_leader_order();
        let mut potentially_detached = Vec::new();
        for &child_id in &previous {
            if let Some(child) = self.layers.get_mut(child_id.0)
                && child.parent == Some(id)
            {
                child.parent = None;
                if parent_was_attached {
                    potentially_detached.push(child_id);
                }
            }
        }
        let mut previous_parents = Vec::new();
        for index in 0.. {
            let Some(child_id) = self
                .layers
                .get(id.0)
                .and_then(|layer| layer.children.get(index).copied())
            else {
                break;
            };
            let Some(child) = self.layers.get_mut(child_id.0) else {
                continue;
            };
            child.repeated_in_parent = child.parent == Some(id);
            if let Some(old) = child.parent.replace(id).filter(|old| *old != id) {
                previous_parents.push(old);
                if track_detachment && !parent_was_attached && self.actually_attached(old) {
                    potentially_detached.push(child_id);
                }
            }
        }
        // Every adopted child belongs to precisely one scene branch.
        // Process each old parent once, even when moving many siblings.
        previous_parents.sort_unstable();
        previous_parents.dedup();
        for old in previous_parents {
            let Some(parent) = self.layers.get_mut(old.0) else {
                continue;
            };
            let mut retained = std::mem::take(&mut parent.children);
            retained.retain(|child| {
                self.layers
                    .get(child.0)
                    .is_some_and(|layer| layer.parent == Some(old))
            });
            if let Some(parent) = self.layers.get_mut(old.0) {
                parent.children = retained;
                parent.generation = next_generation(&mut self.next_generation);
            }
            self.changed(old);
            self.reset_children_cull_bounds(old);
        }
        self.reset_children_cull_bounds(id);
        // Only a real departure from the attached scene notifies. A
        // reordered child or atomic adoption into another attached parent
        // is still attached after both sides of the change settle.
        let mut notified = std::collections::HashSet::new();
        for child in potentially_detached {
            if !self.actually_attached(child) && notified.insert(child) {
                if self.leader_layers != 0 {
                    self.clear_detached_leader_links(child);
                }
                self.notify_composition_subtree(child, true);
            }
        }
        self.previous_children = previous;
    }

    /// [`Self::replace_children`] for a layer without children that gets one or
    /// two which are in no other list, as mounting does for every layer.
    /// Returns whether it was that.
    fn adopt_first_children(&mut self, id: LayerId, children: &[LayerId]) -> bool {
        let Some(layer) = self.layers.get(id.0) else {
            return false;
        };
        if !layer.children.is_empty()
            || children.len() > layer.children.inline_size()
            || matches!(children, [first, second] if first == second)
            || !children.iter().all(|child| {
                self.layers
                    .get(child.0)
                    .is_some_and(|child| child.parent.is_none())
            })
        {
            return false;
        }
        for child in children {
            let child = self.layers.get_mut(child.0).expect("child found above");
            child.parent = Some(id);
            child.repeated_in_parent = false;
        }
        let layer = self.layers.get_mut(id.0).expect("parent found above");
        layer.children = LayerChildren::from_slice(children);
        layer.generation = next_generation(&mut self.next_generation);
        self.changed(id);
        self.forget_leader_order();
        self.reset_children_cull_bounds(id);
        true
    }

    /// Marks one retained layer subtree as detachable presentation content.
    /// The marker is renderer-neutral and does not alter layout, painting, or
    /// the retained layer topology.
    pub fn set_surface_partition(&mut self, id: LayerId, partition: Option<SurfacePartitionId>) {
        let Some(layer) = self.layers.get_mut(id.0) else {
            return;
        };
        let had_partition = std::mem::replace(&mut layer.partitioned, partition.is_some());
        let current = had_partition
            .then(|| self.partitioned.iter().position(|(layer, _)| *layer == id))
            .flatten();
        match (current, partition) {
            (None, None) => return,
            (Some(index), Some(partition)) => {
                let current = &mut self.partitioned[index].1;
                if *current == partition {
                    return;
                }
                *current = partition;
            }
            (Some(index), None) => {
                self.partitioned.remove(index);
                self.reset_cull_bounds(id);
            }
            (None, Some(partition)) => {
                self.partitioned.push((id, partition));
                self.reset_cull_bounds(id);
            }
        }
        self.partitions_touched = true;
    }

    fn surface_partition(&self, id: LayerId) -> Option<SurfacePartitionId> {
        self.partitioned
            .iter()
            .find_map(|&(layer, partition)| (layer == id).then_some(partition))
    }

    /// Whether any layer carries a surface partition, and so whether a
    /// flattened scene can hold partition markers at all.
    #[must_use]
    pub fn has_surface_partitions(&self) -> bool {
        !self.partitioned.is_empty()
    }

    /// Clears every detachable-surface marker. WidgetTree reapplies markers for
    /// the currently visible transient portals before flattening each frame.
    pub fn clear_surface_partitions(&mut self) {
        if self.partitioned.is_empty() {
            return;
        }
        // Keep the list's storage for the markers the host sets next.
        while let Some((id, _)) = self.partitioned.pop() {
            if let Some(layer) = self.layers.get_mut(id.0) {
                layer.partitioned = false;
            }
            self.reset_cull_bounds(id);
        }
        self.partitions_touched = true;
    }
    pub fn update_picture(&mut self, id: LayerId, display_list: DisplayList, bounds: Rect) {
        self.replace_picture(id, display_list.into_nested(), bounds);
    }

    fn replace_picture(&mut self, id: LayerId, picture: impl Into<Arc<DisplayList>>, bounds: Rect) {
        if let Some(layer) = self.layers.get_mut(id.0)
            && let LayerKind::Picture {
                display_list: current,
                bounds: current_bounds,
            } = &mut layer.kind
        {
            *current = picture.into();
            let moved = *current_bounds != bounds;
            *current_bounds = bounds;
            self.picture_replaced(id, moved);
        }
    }
    /// Records that picture layer `id`'s recording changed, and its bounds
    /// too when `moved`.
    fn picture_replaced(&mut self, id: LayerId, moved: bool) {
        if let Some(layer) = self.layers.get_mut(id.0) {
            layer.generation = next_generation(&mut self.next_generation);
        }
        self.note_repaint(id, moved);
        self.diagnostics.picture_layers_repainted += 1;
        if moved {
            self.reset_cull_bounds(id);
        }
    }
    /// Replaces a picture layer's contents only when `display_list` or
    /// `bounds` differ from what it holds, copying the list in that case.
    /// A repaint that records the same picture keeps the retained one and its
    /// generation, so a caller can record into one reused buffer without
    /// allocating per layer. Returns whether the layer changed.
    pub fn update_picture_if_changed(
        &mut self,
        id: LayerId,
        display_list: &DisplayList,
        bounds: Rect,
    ) -> bool {
        if display_list.slot_table().is_some() {
            return self.update_picture_if_changed(id, &display_list.expanded(), bounds);
        }
        let Some(layer) = self.layers.get_mut(id.0) else {
            return false;
        };
        let LayerKind::Picture {
            display_list: current,
            bounds: current_bounds,
        } = &mut layer.kind
        else {
            return false;
        };
        if **current == *display_list {
            let moved = *current_bounds != bounds;
            if moved {
                // Most containers paint nothing, so their first paint only
                // gives the empty picture its size.
                *current_bounds = bounds;
                self.picture_replaced(id, true);
            }
            return moved;
        }
        // Repeated labels and thumbnails often paint identical short lists.
        // Compare the resource identity first to avoid walking unrelated glyph
        // runs, then compare every command (including color, geometry and clip).
        let commands = display_list.commands();
        let resource = |commands: &[PaintCommand]| match commands {
            [PaintCommand::Image { image, .. }] => Some((0, image.id().0)),
            [PaintCommand::GlyphRun { run, .. }]
            | [
                PaintCommand::PushClip { .. },
                PaintCommand::GlyphRun { run, .. },
                PaintCommand::PopClip,
            ] => Some((1, Arc::as_ptr(run) as usize as u64)),
            _ => None,
        };
        let mut shared = None;
        if let Some(key) = resource(commands) {
            let mut position = self.recent_pictures.len() - 1;
            for (index, candidate) in self.recent_pictures.iter().enumerate() {
                let Some((
                    LayerKind::Picture {
                        display_list: other,
                        ..
                    },
                    _,
                )) = candidate.and_then(|candidate| self.layer(candidate))
                else {
                    continue;
                };
                if resource(other.commands()) == Some(key) && **other == *display_list {
                    shared = Some(Arc::clone(other));
                    position = index;
                    break;
                }
            }
            self.recent_pictures[..=position].rotate_right(1);
            self.recent_pictures[0] = Some(id);
        }
        if let Some(picture) = shared {
            self.replace_picture(id, picture, bounds);
            return true;
        }
        // Copy into the retained recording's own buffer when nothing else
        // holds it: no renderer cache keeps it, so no one can tell.
        if let Some(Layer {
            kind:
                LayerKind::Picture {
                    display_list: current,
                    bounds: current_bounds,
                },
            ..
        }) = self.layers.get_mut(id.0)
            && Arc::get_mut(current).is_some_and(|current| current.reuse_for_copy_of(display_list))
        {
            let moved = *current_bounds != bounds;
            *current_bounds = bounds;
            self.picture_replaced(id, moved);
            return true;
        }
        self.replace_picture(id, Arc::new(display_list.exact_copy()), bounds);
        true
    }
    /// Requests recomposition of a live layer without replacing its
    /// attachment or altering its recorded pictures.
    pub fn mark_layer_needs_composition(&mut self, id: LayerId) -> bool {
        let Some(layer) = self.layers.get_mut(id.0) else {
            return false;
        };
        layer.generation = next_generation(&mut self.next_generation);
        self.changed(id);
        true
    }

    pub fn update_transform(&mut self, id: LayerId, transform: Transform) -> bool {
        let Some(layer) = self.layers.get_mut(id.0) else {
            return false;
        };
        let LayerKind::Transform {
            transform: current, ..
        } = &mut layer.kind
        else {
            return false;
        };
        if *current == transform {
            return false;
        }
        let previous = std::mem::replace(current, transform);
        layer.generation = next_generation(&mut self.next_generation);
        // A slot carries the change to the scene, but the layer changed.
        self.note_change(id);
        self.annotations_dirty = true;
        if !self.slot_transform_changed(id, previous) {
            self.scene_dirty = true;
        }
        self.diagnostics.transform_updates += 1;
        self.reset_cull_bounds(id);
        true
    }
    /// Sets the sampling a transform layer resamples its rasterized subtree
    /// with (Flutter `Transform.filterQuality`, applied through
    /// `ImageFilter.matrix`), or clears it so the subtree is drawn through
    /// the transform.
    pub fn update_transform_sampling(
        &mut self,
        id: LayerId,
        sampling: Option<ImageSampling>,
    ) -> bool {
        let Some(layer) = self.layers.get_mut(id.0) else {
            return false;
        };
        let LayerKind::Transform {
            sampling: current, ..
        } = &mut layer.kind
        else {
            return false;
        };
        if *current == sampling {
            return false;
        }
        let changes_cull = current.is_some() != sampling.is_some();
        *current = sampling;
        layer.generation = next_generation(&mut self.next_generation);
        self.visual_changed(id);
        // A resampled subtree renders through a texture: start over as an
        // ordinary layer.
        self.slots.remove(id);
        if changes_cull {
            self.reset_cull_bounds(id);
        }
        true
    }
    pub fn update_clip(&mut self, id: LayerId, rect: Rect) -> bool {
        let Some(layer) = self.layers.get_mut(id.0) else {
            return false;
        };
        let LayerKind::ClipRect { rect: current, .. } = &mut layer.kind else {
            return false;
        };
        if *current == rect {
            return false;
        }
        *current = rect;
        self.clip_paths.remove(&id);
        layer.generation = next_generation(&mut self.next_generation);
        self.changed(id);
        self.diagnostics.clip_updates += 1;
        true
    }
    /// Changes coverage without recalculating the clip geometry.
    pub fn update_clip_rect_coverage(&mut self, id: LayerId, coverage: ClipCoverage) -> bool {
        let Some(layer) = self.layers.get_mut(id.0) else {
            return false;
        };
        let LayerKind::ClipRect {
            coverage: current, ..
        } = &mut layer.kind
        else {
            return false;
        };
        if *current == coverage {
            return false;
        }
        *current = coverage;
        layer.generation = next_generation(&mut self.next_generation);
        self.changed(id);
        self.diagnostics.clip_updates += 1;
        true
    }
    pub fn update_clip_rrect(&mut self, id: LayerId, rrect: RRect) -> bool {
        let Some(layer) = self.layers.get_mut(id.0) else {
            return false;
        };
        let LayerKind::ClipRRect { rrect: current, .. } = &mut layer.kind else {
            return false;
        };
        if *current == rrect {
            return false;
        }
        *current = rrect;
        self.clip_paths.remove(&id);
        layer.generation = next_generation(&mut self.next_generation);
        self.changed(id);
        self.diagnostics.clip_updates += 1;
        true
    }
    /// Updates a clip without replacing its retained layer when the
    /// geometry changes between an analytic shape and a nonzero-fill path.
    #[doc(hidden)]
    pub fn update_clip_geometry(
        &mut self,
        id: LayerId,
        geometry: LayerClipGeometry,
        coverage: ClipCoverage,
    ) -> bool {
        let Some(layer) = self.layers.get_mut(id.0) else {
            return false;
        };
        let same_geometry = match (&mut layer.kind, &geometry) {
            (
                LayerKind::ClipRect {
                    rect,
                    coverage: current,
                },
                LayerClipGeometry::Rect(next),
            ) => (*rect == *next).then_some(current),
            (
                LayerKind::ClipRRect {
                    rrect,
                    coverage: current,
                },
                LayerClipGeometry::RRect(next),
            ) => (*rrect == *next).then_some(current),
            (
                LayerKind::ClipPath {
                    path,
                    fill_rule: FillRule::NonZero,
                    coverage: current,
                },
                LayerClipGeometry::Path(next),
            ) => (Arc::ptr_eq(path, next) || path.as_ref() == next.as_ref()).then_some(current),
            (
                LayerKind::ClipOval {
                    rect,
                    coverage: current,
                },
                LayerClipGeometry::Oval(next),
            ) => (*rect == *next).then_some(current),
            (
                LayerKind::ClipRSuperellipse {
                    shape,
                    coverage: current,
                    ..
                },
                LayerClipGeometry::RSuperellipse(next),
            ) => (*shape == *next).then_some(current),
            (
                LayerKind::ClipRect { .. }
                | LayerKind::ClipRRect { .. }
                | LayerKind::ClipRSuperellipse { .. }
                | LayerKind::ClipPath { .. }
                | LayerKind::ClipOval { .. },
                _,
            ) => None,
            _ => return false,
        };
        if let Some(current) = same_geometry {
            if *current == coverage {
                return false;
            }
            *current = coverage;
        } else {
            layer.kind = match geometry {
                LayerClipGeometry::Rect(rect) => LayerKind::ClipRect { rect, coverage },
                LayerClipGeometry::RRect(rrect) => LayerKind::ClipRRect { rrect, coverage },
                LayerClipGeometry::Path(path) => LayerKind::ClipPath {
                    path,
                    fill_rule: FillRule::NonZero,
                    coverage,
                },
                LayerClipGeometry::Oval(rect) => LayerKind::ClipOval { rect, coverage },
                LayerClipGeometry::RSuperellipse(shape) => LayerKind::ClipRSuperellipse {
                    shape,
                    path: Arc::new(shape.to_path()),
                    coverage,
                },
            };
            self.clip_paths.remove(&id);
        }
        layer.generation = next_generation(&mut self.next_generation);
        self.changed(id);
        self.diagnostics.clip_updates += 1;
        true
    }

    /// Reuses the retained clip geometry (including any fallback path) when
    /// only its coverage and composition policy changes.
    pub fn update_clip_rrect_coverage(&mut self, id: LayerId, coverage: ClipCoverage) -> bool {
        self.update_shape_clip_coverage(id, coverage, false)
    }
    /// Updates oval coverage without invalidating cached clip geometry.
    pub fn update_clip_oval_coverage(&mut self, id: LayerId, coverage: ClipCoverage) -> bool {
        self.update_shape_clip_coverage(id, coverage, true)
    }
    fn update_shape_clip_coverage(
        &mut self,
        id: LayerId,
        coverage: ClipCoverage,
        oval: bool,
    ) -> bool {
        let Some(layer) = self.layers.get_mut(id.0) else {
            return false;
        };
        let current = match (&mut layer.kind, oval) {
            (LayerKind::ClipRRect { coverage, .. }, false)
            | (LayerKind::ClipOval { coverage, .. }, true) => coverage,
            _ => return false,
        };
        if *current == coverage {
            return false;
        }
        *current = coverage;
        layer.generation = next_generation(&mut self.next_generation);
        self.changed(id);
        self.diagnostics.clip_updates += 1;
        true
    }
    pub fn update_clip_oval(&mut self, id: LayerId, rect: Rect) -> bool {
        let Some(layer) = self.layers.get_mut(id.0) else {
            return false;
        };
        let LayerKind::ClipOval { rect: current, .. } = &mut layer.kind else {
            return false;
        };
        if *current == rect {
            return false;
        }
        *current = rect;
        self.clip_paths.remove(&id);
        layer.generation = next_generation(&mut self.next_generation);
        self.changed(id);
        self.diagnostics.clip_updates += 1;
        true
    }
    pub fn update_clip_path(&mut self, id: LayerId, path: Arc<Path>, fill_rule: FillRule) -> bool {
        let Some(layer) = self.layers.get_mut(id.0) else {
            return false;
        };
        let LayerKind::ClipPath {
            path: current_path,
            fill_rule: current_rule,
            ..
        } = &mut layer.kind
        else {
            return false;
        };
        if **current_path == *path && *current_rule == fill_rule {
            return false;
        }
        *current_path = path;
        *current_rule = fill_rule;
        self.clip_paths.remove(&id);
        layer.generation = next_generation(&mut self.next_generation);
        self.changed(id);
        self.diagnostics.clip_updates += 1;
        true
    }
    /// Changes the path's coverage without discarding its resolved geometry.
    pub fn update_clip_path_coverage(&mut self, id: LayerId, coverage: ClipCoverage) -> bool {
        let Some(layer) = self.layers.get_mut(id.0) else {
            return false;
        };
        let LayerKind::ClipPath {
            coverage: current, ..
        } = &mut layer.kind
        else {
            return false;
        };
        if *current == coverage {
            return false;
        }
        *current = coverage;
        layer.generation = next_generation(&mut self.next_generation);
        self.changed(id);
        self.diagnostics.clip_updates += 1;
        true
    }
    /// Updates only the group alpha. This deliberately does not change the
    /// content generation, allowing a cached offscreen texture to be reused
    /// while an opacity animation is ticking.
    pub fn update_opacity(&mut self, id: LayerId, alpha: f32) -> bool {
        let Some(layer) = self.layers.get_mut(id.0) else {
            return false;
        };
        let (LayerKind::Opacity { alpha: current } | LayerKind::ImageOpacity { alpha: current }) =
            &mut layer.kind
        else {
            return false;
        };
        let alpha = normalize_opacity(alpha);
        if *current == alpha {
            return false;
        }
        let previous = std::mem::replace(current, alpha);
        if matches!(layer.kind, LayerKind::Opacity { .. }) && (previous < 1.) != (alpha < 1.) {
            self.reset_cull_bounds(id);
        }
        // A slot carries the change to the scene, but the layer changed.
        self.note_change(id);
        if !self.slot_opacity_changed(id, previous) {
            self.scene_dirty = true;
        }
        self.diagnostics.opacity_updates += 1;
        true
    }
    /// Updates Gaussian parameters without changing the retained source
    /// generation. A backend recomputes only the filtered result.
    pub fn update_blur(&mut self, id: LayerId, blur: GaussianBlur) -> bool {
        let Some(layer) = self.layers.get_mut(id.0) else {
            return false;
        };
        let LayerKind::Blur { blur: current, .. } = &mut layer.kind else {
            return false;
        };
        let blur = GaussianBlur::new(blur.sigma_x, blur.sigma_y);
        if *current == blur {
            return false;
        }
        *current = blur;
        self.visual_changed(id);
        true
    }
    /// Changes the kernel used to filter a retained source. Does not repaint it.
    pub fn update_blur_profile(&mut self, id: LayerId, profile: crate::BlurProfile) -> bool {
        let Some(layer) = self.layers.get_mut(id.0) else {
            return false;
        };
        let LayerKind::Blur {
            profile: current, ..
        } = &mut layer.kind
        else {
            return false;
        };
        if *current == profile {
            return false;
        }
        *current = profile;
        self.visual_changed(id);
        true
    }

    /// Changes the blur edge sampling policy without invalidating its source.
    pub fn update_blur_tile_mode(&mut self, id: LayerId, tile_mode: crate::TileMode) -> bool {
        let Some(layer) = self.layers.get_mut(id.0) else {
            return false;
        };
        let LayerKind::Blur {
            tile_mode: current, ..
        } = &mut layer.kind
        else {
            return false;
        };
        if *current == tile_mode {
            return false;
        }
        *current = tile_mode;
        self.visual_changed(id);
        true
    }
    /// Changes a bounded blur's sampling rectangle, without changing layout.
    pub fn update_blur_sample_bounds(&mut self, id: LayerId, bounds: Option<Rect>) -> bool {
        let Some(layer) = self.layers.get_mut(id.0) else {
            return false;
        };
        let LayerKind::Blur {
            sample_bounds: current,
            ..
        } = &mut layer.kind
        else {
            return false;
        };
        if *current == bounds {
            return false;
        }
        *current = bounds;
        self.visual_changed(id);
        true
    }
    /// Changes the morphology operator or radii without changing source pixels.
    pub fn update_morphology(&mut self, id: LayerId, filter: Morphology) -> bool {
        let Some(layer) = self.layers.get_mut(id.0) else {
            return false;
        };
        let LayerKind::Morphology { filter: current } = &mut layer.kind else {
            return false;
        };
        let filter = Morphology::new(filter.op, filter.radius_x, filter.radius_y);
        if *current == filter {
            return false;
        }
        *current = filter;
        self.visual_changed(id);
        true
    }
    /// Changes the viewport stretch presentation without invalidating its
    /// retained source merely because the animation advances.
    pub fn update_viewport_stretch(
        &mut self,
        id: LayerId,
        axis: Axis,
        strength: f32,
        size: Size,
    ) -> bool {
        let Some(layer) = self.layers.get_mut(id.0) else {
            return false;
        };
        let LayerKind::ViewportStretch {
            axis: current_axis,
            strength: current_strength,
            size: current_size,
        } = &mut layer.kind
        else {
            return false;
        };
        let strength = finite_or_zero(strength).clamp(-1., 1.);
        let size = Size::maybe_new(size.width, size.height).unwrap_or(Size::ZERO);
        if (*current_axis, *current_strength, *current_size) == (axis, strength, size) {
            return false;
        }
        *current_axis = axis;
        *current_strength = strength;
        *current_size = size;
        self.visual_changed(id);
        true
    }

    /// Updates shadow presentation properties without changing source pixels.
    /// Sigma invalidates the filtered mask; offset/color remain composite-only
    /// in GPU backends.
    pub fn update_drop_shadow(&mut self, id: LayerId, shadow: DropShadowEffect) -> bool {
        let Some(layer) = self.layers.get_mut(id.0) else {
            return false;
        };
        let LayerKind::DropShadow { shadow: current } = &mut layer.kind else {
            return false;
        };
        let shadow = DropShadowEffect::asymmetric(
            shadow.offset,
            shadow.sigma_x,
            shadow.sigma_y,
            shadow.color,
        )
        .glyph_clear_mask(shadow.glyph_clear_mask)
        .shadow_only(shadow.shadow_only);
        if *current == shadow {
            return false;
        }
        *current = shadow;
        self.visual_changed(id);
        true
    }
    pub fn update_color_filter(&mut self, id: LayerId, filter: ColorFilter) -> bool {
        let Some(layer) = self.layers.get_mut(id.0) else {
            return false;
        };
        let LayerKind::ColorFilter { filter: current } = &mut layer.kind else {
            return false;
        };
        if **current == filter {
            return false;
        }
        *current = Arc::new(filter);
        self.visual_changed(id);
        true
    }
    /// Switches between image-paint filtering and isolated filtering.
    /// Returns whether the retained scene needs rebuilding.
    pub fn set_color_filter_source_bounded(&mut self, id: LayerId, bounded: bool) -> bool {
        let Some(layer) = self.layers.get_mut(id.0) else {
            return false;
        };
        if !matches!(layer.kind, LayerKind::ColorFilter { .. })
            || std::mem::replace(&mut layer.color_filter_source_bounded, bounded) == bounded
        {
            return false;
        }
        self.visual_changed(id);
        true
    }
    pub fn update_blend(&mut self, id: LayerId, mode: BlendMode) -> bool {
        let Some(layer) = self.layers.get_mut(id.0) else {
            return false;
        };
        let LayerKind::Blend { mode: current } = &mut layer.kind else {
            return false;
        };
        if *current == mode {
            return false;
        }
        *current = mode;
        self.visual_changed(id);
        true
    }
    pub fn update_shader_mask(
        &mut self,
        id: LayerId,
        shader: Brush,
        blend_mode: BlendMode,
        mask_size: Size,
        mask_transform: Transform,
    ) -> bool {
        let Some(layer) = self.layers.get_mut(id.0) else {
            return false;
        };
        let LayerKind::ShaderMask {
            shader: current_shader,
            blend_mode: current_mode,
            mask_size: current_size,
            mask_transform: current_transform,
        } = &mut layer.kind
        else {
            return false;
        };
        if **current_shader == shader
            && *current_mode == blend_mode
            && *current_size == mask_size
            && **current_transform == mask_transform
        {
            return false;
        }
        *current_shader = Arc::new(shader);
        *current_mode = blend_mode;
        *current_size = mask_size;
        *current_transform = Arc::new(mask_transform);
        layer.generation = next_generation(&mut self.next_generation);
        self.visual_changed(id);
        true
    }
    pub fn update_shader_mask_blend(&mut self, id: LayerId, blend_mode: BlendMode) -> bool {
        let Some(layer) = self.layers.get_mut(id.0) else {
            return false;
        };
        let LayerKind::ShaderMask {
            blend_mode: current,
            ..
        } = &mut layer.kind
        else {
            return false;
        };
        if *current == blend_mode {
            return false;
        }
        *current = blend_mode;
        layer.generation = next_generation(&mut self.next_generation);
        self.visual_changed(id);
        true
    }
    pub fn update_backdrop_filter(
        &mut self,
        id: LayerId,
        blur: GaussianBlur,
        blend_mode: BlendMode,
        enabled: bool,
    ) -> bool {
        let Some(layer) = self.layers.get_mut(id.0) else {
            return false;
        };
        let LayerKind::BackdropFilter {
            effect,
            blend_mode: current_mode,
            enabled: current_enabled,
            ..
        } = &mut layer.kind
        else {
            return false;
        };
        let blur = GaussianBlur::new(blur.sigma_x, blur.sigma_y);
        if effect.blur == blur && *current_mode == blend_mode && *current_enabled == enabled {
            return false;
        }
        if effect.blur != blur {
            Arc::make_mut(effect).blur = blur;
        }
        *current_mode = blend_mode;
        *current_enabled = enabled;
        layer.generation = next_generation(&mut self.next_generation);
        self.visual_changed(id);
        true
    }
    pub fn update_annotated_region(
        &mut self,
        id: LayerId,
        annotation: Annotation,
        sized: bool,
        size: Size,
    ) -> bool {
        let Some(layer) = self.layers.get_mut(id.0) else {
            return false;
        };
        let LayerKind::AnnotatedRegion {
            annotation: current_annotation,
            sized: current_sized,
            size: current_size,
        } = &mut layer.kind
        else {
            return false;
        };
        if *current_annotation == annotation && *current_sized == sized && *current_size == size {
            return false;
        }
        *current_annotation = annotation;
        *current_sized = sized;
        *current_size = size;
        layer.generation = next_generation(&mut self.next_generation);
        self.changed(id);
        true
    }
    pub fn update_leader(&mut self, id: LayerId, link: LayerLink, size: Size) -> bool {
        let Some(layer) = self.layers.get_mut(id.0) else {
            return false;
        };
        let LayerKind::Leader {
            link: current_link,
            size: current_size,
            publisher,
            ..
        } = &mut layer.kind
        else {
            return false;
        };
        if *current_link == link && *current_size == size {
            return false;
        }
        // The rebound layer releases only its own publication; a non-owner
        // rebind must not clear the winner it never displaced.
        current_link.clear_if_owned_by(publisher);
        *current_link = link;
        *current_size = size;
        layer.generation = next_generation(&mut self.next_generation);
        self.changed(id);
        self.forget_leader_order();
        true
    }
    pub fn update_leader_size(&mut self, id: LayerId, size: Size) -> bool {
        let Some(layer) = self.layers.get_mut(id.0) else {
            return false;
        };
        let LayerKind::Leader { size: current, .. } = &mut layer.kind else {
            return false;
        };
        if *current == size {
            return false;
        }
        *current = size;
        layer.generation = next_generation(&mut self.next_generation);
        self.changed(id);
        true
    }
    /// Changes a leader's offset for painting, lookups and link publication.
    pub fn update_leader_offset(&mut self, id: LayerId, offset: Offset) -> bool {
        let Some(layer) = self.layers.get_mut(id.0) else {
            return false;
        };
        let LayerKind::Leader {
            offset: current, ..
        } = &mut layer.kind
        else {
            return false;
        };
        if *current == offset {
            return false;
        }
        *current = offset;
        layer.generation = next_generation(&mut self.next_generation);
        self.changed(id);
        self.reset_cull_bounds(id);
        true
    }
    pub fn update_follower(&mut self, id: LayerId, follower: FollowerLayer) -> bool {
        let Some(layer) = self.layers.get_mut(id.0) else {
            return false;
        };
        let LayerKind::Follower(current) = &mut layer.kind else {
            return false;
        };
        if *current == follower {
            return false;
        }
        *current = follower;
        layer.generation = next_generation(&mut self.next_generation);
        self.changed(id);
        true
    }
    /// World-space logical bounds captured by the most recent [`Self::flatten`]
    /// call. This keeps coordinate diagnostics out of the renderer hot path.
    #[must_use]
    pub fn flattened_pictures(&self) -> &[FlattenedPicture] {
        if self.reuse.slotted {
            self.placed_pictures
                .get_or_init(|| self.place_slot_pictures())
        } else {
            &self.flattened_pictures
        }
    }
    #[must_use]
    pub fn flattened_annotations(&self) -> &[FlattenedAnnotation] {
        self.annotation_scene.flattened()
    }
    /// Returns the front-most matching annotation at the world-space point
    /// in the scene published by the most recent flatten.
    #[must_use]
    pub fn find_annotation<T: Any + Clone>(&self, point: Offset) -> Option<T> {
        self.annotation_scene
            .annotations_at::<T>(point)
            .next()
            .map(|(value, _)| value.clone())
    }

    #[must_use]
    pub fn find_annotations<T: Any + Clone>(&self, point: Offset) -> Vec<T> {
        self.annotation_scene
            .annotations_at::<T>(point)
            .map(|(value, _)| value.clone())
            .collect()
    }

    /// Returns matching annotations in front-to-back order, with their local
    /// positions. An opaque hit absorbs lower siblings but never another
    /// type's results.
    #[must_use]
    pub fn find_annotation_entries<T: Any + Clone>(
        &self,
        point: Offset,
    ) -> Vec<AnnotationEntry<T>> {
        self.annotation_scene
            .annotations_at::<T>(point)
            .map(|(value, local_position)| AnnotationEntry {
                annotation: value.clone(),
                local_position,
            })
            .collect()
    }

    /// Returns the first live annotation in this layer and its descendants.
    /// The point is in the coordinate space of the selected layer's parent;
    /// the selected layer's own transform and clips still apply. This does
    /// not publish a frame or change the cached world-space results. Linked
    /// followers continue to use the leader's most recent publication.
    #[must_use]
    pub fn find_annotation_in_layer<T: Any + Clone>(
        &self,
        layer: LayerId,
        point: Offset,
    ) -> Option<T> {
        self.annotation_subtree(layer)
            .annotations_at::<T>(point)
            .next()
            .map(|(value, _)| value.clone())
    }

    /// Returns all live matching annotations in front-to-back order within
    /// the selected subtree, using the same coordinates as
    /// [`Self::find_annotation_in_layer`].
    #[must_use]
    pub fn find_annotations_in_layer<T: Any + Clone>(
        &self,
        layer: LayerId,
        point: Offset,
    ) -> Vec<T> {
        self.annotation_subtree(layer)
            .annotations_at::<T>(point)
            .map(|(value, _)| value.clone())
            .collect()
    }

    /// Returns live annotation values and the query point in each matched
    /// annotation's local coordinates, in front-to-back order.
    #[must_use]
    pub fn find_annotation_entries_in_layer<T: Any + Clone>(
        &self,
        layer: LayerId,
        point: Offset,
    ) -> Vec<AnnotationEntry<T>> {
        self.annotation_subtree(layer)
            .annotations_at::<T>(point)
            .map(|(value, local_position)| AnnotationEntry {
                annotation: value.clone(),
                local_position,
            })
            .collect()
    }

    fn annotation_subtree(&self, layer: LayerId) -> AnnotationScene {
        let origin = (!self.followers.is_empty())
            .then(|| self.layer_parent_world_transform(layer))
            .flatten()
            .and_then(|to_world| Some((to_world, to_world.inverse()?)));
        let mut annotations = AnnotationScene::for_subtree(origin);
        if !self.annotated.is_empty() {
            annotations.collect(self, layer, Transform::IDENTITY);
        }
        annotations
    }

    fn layer_parent_world_transform(&self, layer: LayerId) -> Option<Transform> {
        let mut ancestors = Vec::new();
        let mut current = layer;
        while Some(current) != self.root {
            let Some(parent) = self.layers.get(current.0)?.parent else {
                break;
            };
            current = parent;
            ancestors.push(&self.layers.get(current.0)?.kind);
        }
        let mut world = Transform::IDENTITY;
        for ancestor in ancestors.into_iter().rev() {
            world = match ancestor {
                LayerKind::Transform { transform, .. } => world.then(*transform),
                LayerKind::ProjectiveTransform { matrix, .. } => {
                    world.then(projective::visible_affine(**matrix)?)
                }
                LayerKind::Leader { offset, .. } => leader_world_transform(world, *offset),
                LayerKind::Follower(follower) => self.follower_transform(world, follower)?,
                _ => world,
            };
        }
        Some(world)
    }

    /// Records the children of an offset layer in its local coordinates.
    /// The layer's position in the window does not enter the image. Bounds
    /// may begin outside the layer, leaving transparent space when rasterized.
    /// Recording publishes a layer-local scene, notifying the captured
    /// layer and its descendants without displaying a window frame.
    #[must_use]
    pub fn record_offset_layer_for_image(
        &mut self,
        id: LayerId,
        bounds: Rect,
        pixel_ratio: f64,
    ) -> Option<LayerImageScene> {
        let (kind, _) = self.layer(id)?;
        let LayerKind::Transform {
            transform,
            sampling: None,
        } = kind
        else {
            return None;
        };
        let layer_to_parent = *transform;
        if !layer_to_parent.is_translation()
            || !bounds.origin.x.is_finite()
            || !bounds.origin.y.is_finite()
            || !pixel_ratio.is_finite()
            || pixel_ratio <= 0.
        {
            return None;
        }
        let pixels = |extent: f32| {
            let physical = (f64::from(extent) * pixel_ratio).ceil();
            (physical > 0. && physical <= f64::from(u32::MAX)).then_some(physical as u32)
        };
        let width = pixels(bounds.size.width)?;
        let height = pixels(bounds.size.height)?;

        let translation = Transform::translation(Offset::new(-bounds.origin.x, -bounds.origin.y));
        let image_bounds = Rect::from_origin_size(Offset::ZERO, bounds.size);
        let mut display_list = DisplayList::new();
        // Normal flattening's cached frame stays intact; the image has its
        // own coordinates, picture placements and transient matrix stages.
        let old_pictures = std::mem::take(&mut self.flattened_pictures);
        let old_matrix_stages = std::mem::take(&mut self.matrix_stages);
        let old_raster_to_world = self.raster_to_world;
        let diagnostics = self.diagnostics;
        if !self.followers.is_empty() {
            // A leader's publication belongs to the containing scene,
            // even if only its follower is in the recording. Map that
            // placement back into the crop without moving either layer.
            self.raster_to_world = self
                .layer_parent_world_transform(id)
                .map(|parent_to_world| {
                    parent_to_world
                        .then(layer_to_parent)
                        .then(Transform::translation(bounds.origin))
                });
        }
        self.recording_layer_image = true;
        self.begin_memo_pass();
        with_recursive_tree_stack(|| {
            self.visit_children(id, false, |tree, child| {
                tree.flatten_layer(child, translation, Some(image_bounds), &mut display_list);
            });
        });
        self.memo_pass = 0;
        self.recording_layer_image = false;
        self.raster_to_world = old_raster_to_world;
        self.flattened_pictures = old_pictures;
        self.matrix_stages = old_matrix_stages;
        self.diagnostics = diagnostics;
        self.notify_composition_subtree(id, false);
        Some(LayerImageScene {
            display_list,
            width,
            height,
            pixel_ratio,
            logical_size: bounds.size,
        })
    }

    #[must_use]
    pub fn flatten(&mut self) -> DisplayList {
        // Nothing changed since the last flatten: the published list, the
        // picture placements and the annotations all still describe the
        // scene. Followers resolve only through what this tree's leaders
        // publish, so linked scenes are no exception.
        if self.partitions_touched {
            self.partitions_touched = false;
            let mut markers = std::mem::take(&mut self.partition_scratch);
            markers.clear();
            markers.extend(
                self.partitioned
                    .iter()
                    .map(|&(layer, partition)| (layer.raw(), partition)),
            );
            markers.sort_unstable_by_key(|(layer, _)| *layer);
            if markers != self.flattened_partitions {
                std::mem::swap(&mut markers, &mut self.flattened_partitions);
                self.scene_dirty = true;
                self.forget_flatten_spans();
            }
            self.partition_scratch = markers;
        }
        if self.patch_published_pictures() {
            self.scene_dirty = false;
        }
        if !self.scene_dirty {
            // A link shared with another tree reports whichever tree
            // published last, so publish even an unchanged scene.
            self.publish_leader_links();
            if self.slots.is_dirty() {
                // Only slots moved: the commands stand, the table changes.
                // Spans point into the placements as recorded, which moving
                // the slots leaves as they are.
                self.placed_pictures.take();
                self.publish_annotations();
                let table = self.slots.table();
                self.flatten_published.set_slot_table(table);
            }
            self.fire_composition_callbacks();
            return self.flatten_published.clone();
        }
        let mut out = std::mem::take(&mut self.flatten_scratch);
        out.clear();
        self.prefetch.clear();
        let bypass_opacity = self.debug_disable_opacity_layers();
        let mut retired = self
            .opacity_sources
            .extract_if(|id| {
                bypass_opacity
                    || self.layers.get(id.0).is_none_or(|layer| {
                        !matches!(layer.kind, LayerKind::Opacity { alpha } if alpha < 1.)
                            || !layer
                                .children
                                .iter()
                                .any(|child| self.layers.contains(child.0))
                    })
            })
            .collect::<Vec<_>>();
        retired.sort_unstable();
        out.set_retired_opacity_sources(retired);
        // The scratch buffer is gone while a reader still holds the list it
        // was published as; size its replacement from the previous scene.
        out.reserve_total(self.flatten_len_hint);
        // A follower is placed by a leader outside the subtree being
        // walked. Marking it changed walks it, and every effect around
        // it, against the leaders this frame publishes. Spans inside slots
        // are keyed by the slot walk state they start in.
        if !self.followers.is_empty() {
            let followers = std::mem::take(&mut self.followers);
            for &follower in &followers {
                self.note_change(follower);
            }
            self.followers = followers;
        }
        self.begin_flatten_spans();
        if let Some(root) = self.root {
            // Leader publication runs as its own pass before any follower
            // resolves, so flatten order cannot strand a follower behind
            // its leader: paint, hit testing, and semantics all read the
            // same post-publication state.
            self.publish_leader_links();
            self.begin_memo_pass();
            if !self.slots.is_empty() {
                self.begin_slot_flatten();
            }
            with_recursive_tree_stack(|| {
                self.flatten_layer(root, Transform::IDENTITY, None, &mut out);
            });
            if !self.slots.is_empty() {
                self.finish_slot_pictures();
                self.reuse.slotted = true;
            }
            self.memo_pass = 0;
        }
        self.publish_annotations();
        self.scene_dirty = false;
        self.flatten_len_hint = out.len();
        if !self.republishes(&out) || self.flatten_published.revision().is_none() {
            // Publish the freshly recorded buffer itself and record the
            // next flatten into the retired one: no copy of the scene, and
            // both buffers keep their capacity once the previous frame's
            // reader has let go of its clone. A new scene gets a new
            // revision; an identical re-recording keeps the published one,
            // so renderers can recognize a frame they already presented.
            out.set_revision(crate::display_list::SceneRevision::next());
            std::mem::swap(&mut out, &mut self.flatten_published);
        }
        // An identical recording may still cull different neighbours.
        self.publish_prefetch();
        // An identical recording may still carry different slot entries.
        let table = self.slots.table();
        self.flatten_published.set_slot_table(table);
        self.finish_flatten_spans();
        // Drop the scratch commands (and any resources they share) while
        // keeping the buffer's capacity where it is not shared.
        out.clear();
        self.flatten_scratch = out;
        self.fire_composition_callbacks();
        self.flatten_published.clone()
    }
    /// Exact world-space clip command for one clip layer. Translation-only
    /// worlds keep every shape analytic; uniform scales additionally keep
    /// rounded corners analytic with scaled radii. Anything a shape cannot
    /// represent falls back to an equivalent tolerance-flattened path,
    /// which stays exact for every affine map. Culling still uses the
    /// bounding box from `clip_world_bounds`: conservative there, never
    /// the emitted shape.
    fn clip_command(&mut self, id: LayerId, kind: &LayerKind, world: Transform) -> PaintCommand {
        match kind {
            LayerKind::ClipRect { rect, coverage } => match clip_space(world) {
                ClipSpace::Translation | ClipSpace::Scale { .. } => {
                    let rect = world.transform_rect_bbox(*rect);
                    if *coverage == ClipCoverage::HardEdge {
                        PaintCommand::PushClip { rect }
                    } else {
                        PaintCommand::PushClipRRect {
                            rrect: RRect::new(rect, crate::CornerRadii::ZERO),
                            coverage: *coverage,
                            isolation: self.clip_isolation(id, *coverage),
                        }
                    }
                }
                ClipSpace::General => {
                    let rect = *rect;
                    PaintCommand::PushClipPath {
                        path: self.memoized_fallback_path(id, move || rect_as_path(rect), world),
                        fill_rule: FillRule::NonZero,
                        coverage: *coverage,
                        isolation: self.clip_isolation(id, *coverage),
                    }
                }
            },
            LayerKind::ClipRRect { rrect, coverage } => match clip_space(world) {
                ClipSpace::Translation => PaintCommand::PushClipRRect {
                    rrect: RRect::new(world.transform_rect_bbox(rrect.rect), rrect.radii),
                    coverage: *coverage,
                    isolation: self.clip_isolation(id, *coverage),
                },
                // Positive uniform scales keep corners circular; anything
                // else (mirrors, nonuniform scales) would move corner
                // ownership, so those shapes fall back to a path.
                ClipSpace::Scale { x, y } if x > 0. && x == y => PaintCommand::PushClipRRect {
                    rrect: RRect::new(world.transform_rect_bbox(rrect.rect), rrect.radii.scaled(x)),
                    coverage: *coverage,
                    isolation: self.clip_isolation(id, *coverage),
                },
                _ => {
                    let (rect, radii) = (rrect.rect, rrect.radii);
                    PaintCommand::PushClipPath {
                        path: self.memoized_fallback_path(
                            id,
                            move || rrect_as_path(rect, radii, fallback_tolerance(world)),
                            world,
                        ),
                        fill_rule: FillRule::NonZero,
                        coverage: *coverage,
                        isolation: self.clip_isolation(id, *coverage),
                    }
                }
            },
            LayerKind::ClipOval { rect, coverage } => match clip_space(world) {
                // Axis-aligned scales keep ovals exact through the box.
                ClipSpace::Translation | ClipSpace::Scale { .. } => PaintCommand::PushClipOval {
                    rect: world.transform_rect_bbox(*rect),
                    coverage: *coverage,
                    isolation: self.clip_isolation(id, *coverage),
                    clip_transform: None,
                },
                // Keep the conic primitive through affine placement. The
                // renderer chooses hard scan conversion or analytic coverage
                // and can apply the mask at a save-layer boundary.
                ClipSpace::General => PaintCommand::PushClipOval {
                    rect: *rect,
                    coverage: *coverage,
                    isolation: self.clip_isolation(id, *coverage),
                    clip_transform: Some(Arc::new(world)),
                },
            },
            LayerKind::ClipRSuperellipse { path, coverage, .. } => PaintCommand::PushClipPath {
                path: self.memoized_clip_path(id, path, world),
                fill_rule: FillRule::NonZero,
                coverage: *coverage,
                isolation: self.clip_isolation(id, *coverage),
            },
            LayerKind::ClipPath {
                path,
                fill_rule,
                coverage,
            } => PaintCommand::PushClipPath {
                path: self.memoized_clip_path(id, path, world),
                fill_rule: *fill_rule,
                coverage: *coverage,
                isolation: self.clip_isolation(id, *coverage),
            },
            _ => unreachable!("clip emitter received a non-clip layer"),
        }
    }
    fn clip_isolation(&self, id: LayerId, coverage: ClipCoverage) -> Option<ClipIsolation> {
        (coverage == ClipCoverage::AntiAliasWithSaveLayer).then(|| ClipIsolation {
            layer: id,
            generation: self.subtree_generation(id),
        })
    }
    /// World-resolved path for a ClipPath layer, reusing the memoized
    /// resolution while the world, path, and rule stand still. Identity
    /// worlds reuse the supplied arc directly so static clips never mint
    /// replacement identities (and backend re-tessellations) per flatten.
    fn memoized_clip_path(&mut self, id: LayerId, path: &Arc<Path>, world: Transform) -> Arc<Path> {
        if world == Transform::IDENTITY {
            return path.clone();
        }
        let owned = path.clone();
        self.memoized_fallback_path(id, move || owned.as_ref().clone(), world)
    }
    /// World-resolved fallback path shared by every clip variant that
    /// emits one. The builder runs only on a memo miss; hits reuse the
    /// retained arc, so unchanged geometry and transform keep one path
    /// identity (and one backend mesh) across flattens. Geometry updates
    /// reset the memo through their own update path, and removal drops
    /// it with the layer.
    fn memoized_fallback_path(
        &mut self,
        id: LayerId,
        build: impl FnOnce() -> Path,
        world: Transform,
    ) -> Arc<Path> {
        if let Some(memo) = self.clip_paths.get(&id)
            && memo.world == world
        {
            return memo.path.clone();
        }
        let resolved = Arc::new(build().transformed(world));
        if self.layers.contains(id.0) {
            let path = Arc::clone(&resolved);
            self.clip_paths.insert(id, ResolvedClipPath { world, path });
        }
        resolved
    }
    /// Forgets the cull bounds of `id` and of every container above it,
    /// after a change to `id` itself (its transform, bounds or kind).
    fn reset_cull_bounds(&mut self, id: LayerId) {
        self.forget_cull_bounds(id, false);
    }

    /// Forgets the cull bounds of `id`, of its content and of every
    /// container above it, after `id`'s child list changed.
    fn reset_children_cull_bounds(&mut self, id: LayerId) {
        self.forget_cull_bounds(id, true);
    }

    /// Every container above `id` sees one of its children change, so its
    /// content bounds go too. A layer whose own bounds were already
    /// unknown stops the walk: its ancestors are unknown as well, and the
    /// content of each was forgotten when that happened.
    fn forget_cull_bounds(&mut self, id: LayerId, children_changed: bool) {
        let mut current = Some(id);
        let mut through_child = children_changed;
        while let Some(layer) = current.and_then(|id| self.layers.get_mut(id.0)) {
            if through_child && let Some(content) = layer.content.as_deref_mut() {
                content.valid = false;
            }
            if layer.cull.take().is_none() {
                break;
            }
            current = layer.parent;
            through_child = true;
        }
    }

    /// The union of the children's cull bounds in `id`'s content space and
    /// whether all of them are cullable, reusing [`Layer::content`] while
    /// the children are unchanged.
    fn content_cull_bounds(&mut self, id: LayerId) -> CullBounds {
        let Some(layer) = self.layers.get_mut(id.0) else {
            return CullBounds::default();
        };
        if let Some(content) = layer.content.as_deref()
            && content.valid
        {
            return content.summary;
        }
        // Small containers re-derive from their children's memoized bounds
        // as cheaply as they would read a cache, so only lists keep one.
        let mut content = (layer.children.len() >= CHILD_INDEX_MIN).then(|| {
            let mut content = layer.content.take().unwrap_or_default();
            content.children.clear();
            content
        });
        // The walk below only goes down, so it cannot miss the list it is
        // lent from; reading the list through the arena for every child
        // would cost as much as reading the child.
        let children = std::mem::take(&mut layer.children);
        let mut bounds = None;
        let mut cullable = true;
        let mut fixed_affine = false;
        let mut every_child_bounded = true;
        for &child in &children {
            let child = self.cull_bounds(child);
            cullable &= child.cullable;
            fixed_affine |= child.fixed_affine;
            let Some(child_bounds) = child.bounds() else {
                every_child_bounded = false;
                continue;
            };
            if let Some(content) = &mut content {
                content.children.push(child_bounds);
            }
            match bounds.map_or(Some(child_bounds), |bounds| {
                try_union_bounds(bounds, child_bounds)
            }) {
                Some(joined) => bounds = Some(joined),
                None => cullable = false,
            }
        }
        let layer = self.layers.get_mut(id.0).expect("live culling layer");
        layer.children = children;
        let summary = CullBounds::new(bounds, cullable, fixed_affine);
        if let Some(mut content) = content {
            let order = if cullable && every_child_bounded {
                ListOrder::detect(&content.children)
            } else {
                None
            };
            if content.order != order {
                content.prediction = Default::default();
            }
            content.order = order;
            if order.is_none() {
                content.children.clear();
            }
            content.summary = summary;
            content.valid = true;
            layer.content = Some(content);
        }
        summary
    }

    /// The children of `id` that can reach `clip` when its content is
    /// drawn with `world`: a contiguous run of an indexed list (see
    /// [`ContentCull::order`]), or `None` to visit every child. The run is
    /// conservative; each child in it is still culled on its own.
    fn visible_children(
        &mut self,
        id: LayerId,
        world: Transform,
        clip: Rect,
    ) -> Option<std::ops::Range<usize>> {
        if self
            .layers
            .get(id.0)
            .is_none_or(|layer| layer.children.len() < CHILD_INDEX_MIN)
        {
            return None;
        }
        // Only an axis-aligned map keeps the clip's preimage a rectangle.
        let [a, b, c, d, _, _] = world.coefficients();
        if b != 0. || c != 0. || a == 0. || d == 0. {
            return None;
        }
        self.content_cull_bounds(id);
        let layer = self.layers.get(id.0)?;
        let content = layer.content.as_deref().filter(|content| content.valid)?;
        let order = content.order?;
        if content.children.len() != layer.children.len() {
            return None;
        }
        let local_clip = conservative(world.inverse()?.try_transform_rect_bbox(clip)?)?;
        let (low, high) = order.extent(local_clip);
        let start = content
            .children
            .partition_point(|rect| order.extent(*rect).1 < low);
        let end = content
            .children
            .partition_point(|rect| order.extent(*rect).0 <= high);
        Some(start..end.max(start))
    }

    /// Flattens the children of `id` that can be visible under `clip`,
    /// counting the indexed ones it skips as culled.
    fn flatten_children(
        &mut self,
        id: LayerId,
        world: Transform,
        clip: Option<Rect>,
        out: &mut DisplayList,
    ) {
        let range = clip.and_then(|clip| self.visible_children(id, world, clip));
        let Some(range) = range else {
            self.visit_children(id, false, |tree, child| {
                tree.flatten_layer(child, world, clip, out)
            });
            return;
        };
        if self.stack_is_due() {
            return self.regrow_mut(|tree| tree.flatten_children(id, world, clip, out));
        }
        let total = self
            .layers
            .get(id.0)
            .map_or(0, |layer| layer.children.len());
        self.diagnostics.layers_culled += (total - range.len()) as u64;
        let predicted_start = self.prefetch.len();
        let edge = clip
            .filter(|_| range.len() < total)
            .and_then(|clip| self.note_prefetch_children(id, world, clip, &range));
        let start = self.child_stack.len();
        if let Some(layer) = self.layers.get(id.0) {
            self.child_stack.extend_from_slice(&layer.children[range]);
        }
        let depth = self.descend();
        for index in start..self.child_stack.len() {
            let child = self.child_stack[index];
            if edge == Some(index - start) {
                self.flatten_predicted_edge(child, world, clip, out, predicted_start);
            } else {
                self.flatten_layer(child, world, clip, out);
            }
        }
        self.ascend(depth);
        self.child_stack.truncate(start);
    }

    /// Local bounds of the pictures under `id`, and whether the subtree can
    /// be culled by them. Picture bounds and transforms are all that move
    /// them, so they are memoized until one of those changes below `id`.
    /// The bounds are conservative: clip shapes are not applied.
    fn cull_bounds(&mut self, id: LayerId) -> CullBounds {
        let Some(layer) = self.layers.get(id.0) else {
            return CullBounds::default();
        };
        if let Some(summary) = layer.cull {
            return summary;
        }
        let mut fixed_affine = slots::fixes_placement(&layer.kind, true);
        if let LayerKind::Transform {
            transform,
            sampling,
        } = &layer.kind
            && !transform.has_drawable_area()
        {
            // A sampled finite singular transform still records its source
            // stage. It has no visual bounds but cannot skip that recording.
            let cullable = sampling.is_none() || !transform.to_kurbo().is_finite();
            let summary = CullBounds::new(None, cullable, fixed_affine);
            self.layers.get_mut(id.0).expect("live culling layer").cull = Some(summary);
            return summary;
        }
        let own_cullable = !layer.partitioned
            && !matches!(
                layer.kind,
                LayerKind::Follower(_)
                    | LayerKind::ProjectiveTransform { .. }
                    | LayerKind::ProjectiveBandGroup { .. }
                    | LayerKind::BackdropFilter { .. }
                    | LayerKind::Morphology { .. }
                    | LayerKind::ViewportStretch { .. }
                    | LayerKind::Blur { .. }
            );
        let (local, own_bounds) = match &layer.kind {
            LayerKind::Picture { bounds, .. } => (Transform::IDENTITY, Some(*bounds)),
            LayerKind::Transform { transform, .. } => (*transform, None),
            LayerKind::Leader { offset, .. } => (Transform::translation(*offset), None),
            _ => (Transform::IDENTITY, None),
        };
        let mut bounds = own_bounds;
        let mut cullable = own_cullable;
        if !layer.children.is_empty() {
            if self.stack_is_due() {
                return self.regrow_mut(|tree| tree.cull_bounds(id));
            }
            let depth = self.descend();
            let content = self.content_cull_bounds(id);
            self.ascend(depth);
            cullable &= content.cullable;
            fixed_affine |= content.fixed_affine;
            if let Some(content_bounds) = content.bounds() {
                // The box of the children's union contains every child's
                // box; the margin covers rounding in the different order.
                // Larger bounds only cull less, never differently.
                match local
                    .try_transform_rect_bbox(content_bounds)
                    .and_then(conservative)
                {
                    Some(placed) => match bounds
                        .map_or(Some(placed), |bounds| try_union_bounds(bounds, placed))
                    {
                        Some(joined) => bounds = Some(joined),
                        None => cullable = false,
                    },
                    // This intermediate coordinate space may overflow even
                    // when an enclosing affine brings the final box back
                    // into range. Disable the bounds shortcut in that case.
                    None => cullable = false,
                }
            }
        }
        let summary = CullBounds::new(bounds, cullable, fixed_affine);
        if let Some(layer) = self.layers.get_mut(id.0) {
            layer.cull = Some(summary);
        }
        summary
    }

    fn flatten_layer(
        &mut self,
        mut id: LayerId,
        world_transform: Transform,
        clip: Option<Rect>,
        out: &mut DisplayList,
    ) {
        let Some(mut layer) = self.layers.get(id.0) else {
            return;
        };
        // Keep retained ownership and observer identity without processing
        // an extra transform in the drawing walk. Sampling and partitions
        // are observable even when the transform itself is identity.
        let mut elided = 0;
        while !layer.partitioned
            && !self.slots.is_slot(id)
            && matches!(layer.kind,
                LayerKind::Transform { transform, sampling: None }
                    if transform == Transform::IDENTITY)
            && let [child] = layer.children.as_slice()
        {
            if elided == 0 && !world_transform.has_drawable_area() {
                self.diagnostics.layers_culled += 1;
                return;
            }
            elided += 1;
            if elided >= self.layers.len() {
                // A bypass chain cannot outlive the number of live layers.
                return;
            }
            id = *child;
            let Some(next) = self.layers.get(id.0) else {
                return;
            };
            layer = next;
        }
        if elided > 0 {
            self.diagnostics.identity_placements_elided += elided as u64;
        }
        let span = match self.begin_span(id, world_transform, clip, out) {
            reuse::SpanStart::Copied => return,
            reuse::SpanStart::Walk(span) => span,
        };
        self.walk_layer(id, world_transform, clip, out);
        if let Some(span) = span {
            self.end_span(id, span, world_transform, clip, out);
        }
    }

    /// Flattens `id` itself, after [`Self::flatten_layer`] found it could
    /// not copy what the last flatten recorded for it. Kept out of line so
    /// that copying, the common case, does not set up a frame for walking.
    #[inline(never)]
    fn walk_layer(
        &mut self,
        id: LayerId,
        world_transform: Transform,
        clip: Option<Rect>,
        out: &mut DisplayList,
    ) {
        let Some(layer) = self.layers.get(id.0) else {
            return;
        };
        let partition = layer
            .partitioned
            .then(|| self.surface_partition(id))
            .flatten();
        // A surface partition (an open popup) is lifted out of its ancestors'
        // paint context after flattening, so ancestor clips never apply to it
        // or its descendants. Ancestor clipping restarts at the partition.
        let clip = if partition.is_some() { None } else { clip };
        // A subtree whose pictures all fall outside the active clip emits
        // nothing visible, so it is skipped without visiting its layers.
        if let Some(active) = clip {
            let cull = self.cull_bounds(id);
            let bounds = cull.bounds();
            let placed = bounds.and_then(|bounds| world_transform.try_transform_rect_bbox(bounds));
            let outside = match bounds {
                None => true,
                Some(_) => placed.is_some_and(|world| !active.intersects(world)),
            };
            if cull.cullable && outside && (cull.fixed_affine || !self.slots.affine_candidate(id)) {
                self.diagnostics.layers_culled += 1;
                self.note_prefetch(id, world_transform, active, placed);
                return;
            }
        }
        if let Some(id) = partition {
            out.push(PaintCommand::PushSurfacePartition { id });
        }
        self.flatten_layer_contents(id, world_transform, clip, out);
        if partition.is_some() {
            out.push(PaintCommand::PopSurfacePartition);
        }
    }

    /// Visits `id`'s children (back to front when `reverse`) without cloning
    /// its child list: ids are staged on a reusable stack so `visit` may
    /// recurse with the tree borrowed mutably.
    fn visit_children(
        &mut self,
        id: LayerId,
        reverse: bool,
        mut visit: impl FnMut(&mut Self, LayerId),
    ) {
        if self.stack_is_due() {
            // One copy of the walk serves every caller that starts over.
            let visit: &mut dyn FnMut(&mut Self, LayerId) = &mut visit;
            return self.regrow_mut(|tree| tree.visit_children(id, reverse, visit));
        }
        let start = self.child_stack.len();
        if let Some(layer) = self.layers.get(id.0) {
            self.child_stack.extend_from_slice(&layer.children);
        }
        let end = self.child_stack.len();
        let depth = self.descend();
        for index in start..end {
            let child = self.child_stack[if reverse {
                start + end - 1 - index
            } else {
                index
            }];
            visit(self, child);
        }
        self.ascend(depth);
        self.child_stack.truncate(start);
    }

    /// Reuses a flattened effect stage's transform while it is unchanged.
    fn matrix_stage(&mut self, id: LayerId, world: Transform) -> Arc<Transform> {
        match self.matrix_stages.get(&id) {
            Some(stage) if **stage == world => Arc::clone(stage),
            _ => {
                let stage = Arc::new(world);
                self.matrix_stages.insert(id, Arc::clone(&stage));
                stage
            }
        }
    }

    fn project_picture_placements(&mut self, start: usize, matrix: Matrix4, clip: Option<Rect>) {
        let (matrix, clip) = if let Some(world) = self.raster_to_world {
            let Some(matrix) = projective::in_scene_coordinates(world, matrix) else {
                self.flattened_pictures.truncate(start);
                return;
            };
            (
                matrix,
                clip.and_then(|rect| world.try_transform_rect_bbox(rect)),
            )
        } else {
            (matrix, clip)
        };
        let project = |rect| {
            projective::projected_bounds(matrix, rect, None)
                .or_else(|| projective::projected_bounds(matrix, rect, clip))
        };
        let mut write = start;
        for index in start..self.flattened_pictures.len() {
            let mut picture = self.flattened_pictures[index];
            let Some(world_bounds) = project(picture.world_bounds) else {
                continue;
            };
            let active_clip = match picture.active_clip {
                Some(source_clip) => {
                    let Some(source_clip) = project(source_clip) else {
                        continue;
                    };
                    Some(if let Some(outer) = clip {
                        let Some(combined) = outer.intersection(source_clip) else {
                            continue;
                        };
                        combined
                    } else {
                        source_clip
                    })
                }
                None => clip,
            };
            if active_clip.is_some_and(|clip| !clip.intersects(world_bounds)) {
                continue;
            }
            picture.world_bounds = world_bounds;
            picture.active_clip = active_clip;
            self.flattened_pictures[write] = picture;
            write += 1;
        }
        self.flattened_pictures.truncate(write);
    }

    fn flatten_projective_pass(
        &mut self,
        id: LayerId,
        projection: (Matrix4, bool),
        world: Transform,
        clip: Option<Rect>,
        piece_clip: Option<Rect>,
        out: &mut DisplayList,
    ) {
        let (matrix, draw_affine_direct) = projection;
        let local_clip = piece_clip.map(|rect| LayerKind::ClipRect {
            rect,
            coverage: ClipCoverage::HardEdge,
        });
        let effective_clip = if let Some(kind) = &local_clip {
            let Some(world_clip) = clip_world_bounds(kind, world) else {
                return;
            };
            let Some(effective) =
                clip.map_or(Some(world_clip), |clip| clip.intersection(world_clip))
            else {
                return;
            };
            Some(effective)
        } else {
            clip
        };
        let Some(scene_matrix) = projective::in_scene_coordinates(world, matrix) else {
            return;
        };
        let Some(bounds) = self.effect_source_bounds(id, world) else {
            return;
        };
        let Some(projected_bounds) =
            projective::projected_bounds(scene_matrix, bounds, effective_clip)
        else {
            return;
        };
        if let Some(kind) = &local_clip {
            out.push(self.clip_command(id, kind, world));
        }
        out.push(PaintCommand::PushProjectiveTransform {
            layer: id,
            matrix: Arc::new(scene_matrix),
            generation: self.children_generation(id, transform_generation(world)),
            bounds,
            projected_bounds,
            draw_affine_direct,
        });
        // Both passes retain the same unclipped source in the centered plane.
        // The renderer can draw a plain affine magnifier straight from it.
        let picture_start = self.flattened_pictures.len();
        // Projection rewrites the children's placements once recorded.
        self.begin_unrecorded();
        self.visit_children(id, false, |tree, child| {
            tree.flatten_layer(child, world, None, out)
        });
        self.end_unrecorded();
        self.project_picture_placements(picture_start, scene_matrix, effective_clip);
        out.push(PaintCommand::PopEffect);
        if local_clip.is_some() {
            out.push(PaintCommand::PopClip);
        }
    }

    fn projective_pieces_bounds(
        matrix: Matrix4,
        pieces: Option<&ProjectivePieces>,
        world: Transform,
        source: Rect,
    ) -> Option<Rect> {
        let pass = |matrix, clip| {
            let matrix = projective::in_scene_coordinates(world, matrix)?;
            projective::projected_bounds(matrix, source, clip)
        };
        let primary_clip =
            pieces.and_then(|piece| world.try_transform_rect_bbox(piece.primary_clip));
        let primary = pass(matrix, primary_clip);
        let band = pieces.and_then(|piece| {
            pass(
                piece.band_matrix,
                Some(world.try_transform_rect_bbox(piece.band)?),
            )
        });
        join_bounds(primary.into_iter().chain(band))
    }

    fn flatten_layer_contents(
        &mut self,
        id: LayerId,
        world_transform: Transform,
        clip: Option<Rect>,
        out: &mut DisplayList,
    ) {
        let Some(layer) = self.layers.get(id.0) else {
            return;
        };
        // An opacity layer without children has no source to isolate.
        // Keep its retained identity, but do not submit an empty pass.
        if matches!(layer.kind, LayerKind::Opacity { .. })
            && !layer
                .children
                .iter()
                .any(|child| self.layers.contains(child.0))
        {
            return;
        }
        let kind = layer.kind.clone();
        if !self.slots.is_empty() {
            self.slots.note_layer(&kind);
        }
        match kind {
            LayerKind::Picture {
                display_list,
                bounds,
            } => {
                let Some(world) = world_transform.try_transform_rect_bbox(bounds) else {
                    // A later transform may bring the picture back into range.
                    // An empty recording cannot be moved back into view.
                    self.slots.note_fixed_content();
                    self.diagnostics.layers_culled += 1;
                    return;
                };
                if let Some(active) = clip
                    && !active.intersects(world)
                {
                    self.diagnostics.layers_culled += 1;
                    self.note_prefetch(id, world_transform, active, Some(world));
                    return;
                }
                self.flattened_pictures.push(FlattenedPicture {
                    layer: id,
                    local_bounds: bounds,
                    world_bounds: self
                        .raster_to_world
                        .and_then(|projection| projection.try_transform_rect_bbox(world))
                        .unwrap_or(world),
                    active_clip: self.slots.reported_clip(clip).map(|clip| {
                        self.raster_to_world
                            .and_then(|projection| projection.try_transform_rect_bbox(clip))
                            .unwrap_or(clip)
                    }),
                });
                if !self.slots.is_empty() {
                    self.slots
                        .note_picture(self.flattened_pictures.len() - 1, world_transform);
                }
                // Share the retained recording rather than copying its
                // commands: a dirty flatten then costs per layer, not per
                // command. A recording that itself shares pictures (a
                // flattened scene re-recorded as a picture) is copied, so
                // references never nest.
                if display_list.is_empty() || display_list.has_pictures() {
                    out.push(PaintCommand::PushTransform {
                        transform: world_transform,
                    });
                    out.extend_from(&display_list);
                    out.push(PaintCommand::PopTransform);
                } else {
                    let picture = crate::PictureRef::new(display_list, id);
                    out.push_placed_picture(world_transform, picture);
                }
            }
            LayerKind::Transform {
                transform: local,
                sampling: Some(sampling),
            } => {
                if !world_transform.then(local).to_kurbo().is_finite() {
                    self.diagnostics.layers_culled += 1;
                    return;
                }
                // Flutter `RenderTransform.paint` with a `filterQuality`: the
                // child paints untransformed into an `ImageFilterLayer` whose
                // `ImageFilter.matrix` resamples it.
                let source_bounds = join_bounds(
                    self.layers
                        .get(id.0)
                        .into_iter()
                        .flat_map(|layer| layer.children.iter().copied())
                        .filter_map(|child| self.subtree_bounds(child, world_transform)),
                );
                let Some(bounds) = source_bounds else {
                    return;
                };
                let filtered_bounds = self.subtree_bounds(id, world_transform).unwrap_or_default();
                out.push(PaintCommand::PushMatrixFilter {
                    layer: id,
                    matrix: Arc::new(local),
                    stage: self.matrix_stage(id, world_transform),
                    sampling,
                    generation: self.subtree_generation(id),
                    bounds,
                    filtered_bounds: Arc::new(filtered_bounds),
                });
                self.visit_children(id, false, |tree, child| {
                    tree.flatten_layer(child, world_transform, None, out)
                });
                out.push(PaintCommand::PopEffect);
            }
            LayerKind::Transform {
                transform: local, ..
            } => {
                let next = world_transform.then(local);
                if !next.has_drawable_area() {
                    self.diagnostics.layers_culled += 1;
                    return;
                }
                if self.slots.is_empty() {
                    self.flatten_children(id, next, clip, out);
                    return;
                }
                let walk = self.slots.walk();
                let mut clip = clip;
                let slot = self.begin_slot(id, world_transform, &mut clip);
                // A slot kept where the last scene recorded it records its
                // content there too; its table entry carries the move.
                let next = match slot {
                    Some((_, _, Some(recorded))) => world_transform.then(recorded),
                    _ => next,
                };
                if let Some((slot, kind, _)) = slot {
                    out.push(PaintCommand::PushSlot { slot, kind });
                }
                self.flatten_children(id, next, clip, out);
                if slot.is_some() {
                    out.push(PaintCommand::PopSlot);
                    self.slots.end_slot(id, walk);
                }
            }
            LayerKind::ProjectiveTransform { matrix, pieces } => {
                if let Some(pieces) = pieces.as_deref() {
                    self.flatten_projective_pass(
                        id,
                        (pieces.band_matrix, true),
                        world_transform,
                        clip,
                        Some(pieces.band),
                        out,
                    );
                }
                self.flatten_projective_pass(
                    id,
                    (*matrix, false),
                    world_transform,
                    clip,
                    pieces.as_deref().map(|p| p.primary_clip),
                    out,
                );
            }
            LayerKind::ProjectiveBandGroup { alpha, viewport } => {
                let bounds = self
                    .effect_source_bounds(id, world_transform)
                    .or_else(|| world_transform.try_transform_rect_bbox(viewport))
                    .unwrap_or_default();
                let isolated =
                    !self.debug_disable_opacity_layers() || opacity_is_transparent(alpha);
                if isolated {
                    out.push(PaintCommand::PushOpacity {
                        layer: id,
                        alpha,
                        generation: self
                            .children_generation(id, transform_generation(world_transform)),
                        bounds,
                    });
                }
                if !opacity_is_transparent(alpha) {
                    self.visit_children(id, false, |tree, child| {
                        let Some((LayerKind::ProjectiveTransform { matrix, pieces }, _)) =
                            tree.layer(child)
                        else {
                            tree.flatten_layer(child, world_transform, clip, out);
                            return;
                        };
                        let (matrix, piece_clip) =
                            (**matrix, pieces.as_deref().map(|p| p.primary_clip));
                        tree.flatten_projective_pass(
                            child,
                            (matrix, false),
                            world_transform,
                            clip,
                            piece_clip,
                            out,
                        );
                    });
                }
                if isolated {
                    out.push(PaintCommand::PopOpacity);
                }
                self.visit_children(id, false, |tree, child| {
                    let Some((
                        LayerKind::ProjectiveTransform {
                            pieces: Some(pieces),
                            ..
                        },
                        _,
                    )) = tree.layer(child)
                    else {
                        return;
                    };
                    let (matrix, piece_clip) = (pieces.band_matrix, pieces.band);
                    tree.flatten_projective_pass(
                        child,
                        (matrix, true),
                        world_transform,
                        clip,
                        Some(piece_clip),
                        out,
                    );
                });
            }
            LayerKind::ClipRect { .. }
            | LayerKind::ClipRRect { .. }
            | LayerKind::ClipOval { .. }
            | LayerKind::ClipRSuperellipse { .. }
            | LayerKind::ClipPath { .. } => {
                if self.debug_disable_clip_layers() {
                    self.visit_children(id, false, |tree, child| {
                        tree.flatten_layer(child, world_transform, clip, out)
                    });
                    return;
                }
                // Conservative world bounds drive culling; the emitted
                // command carries the exact shape (or its path fallback),
                // never the box.
                let Some(shape_bounds) = clip_world_bounds(&kind, world_transform) else {
                    self.diagnostics.layers_culled += 1;
                    return;
                };
                let next_clip = match clip {
                    Some(active) => active.intersection(shape_bounds),
                    None => Some(shape_bounds),
                };
                if next_clip.is_none() {
                    self.diagnostics.layers_culled += 1;
                    return;
                }
                if let LayerKind::ClipPath {
                    path,
                    fill_rule,
                    coverage,
                } = &kind
                    && *coverage != ClipCoverage::AntiAliasWithSaveLayer
                    && world_transform != Transform::IDENTITY
                    && matches!(clip_space(world_transform), ClipSpace::Translation)
                {
                    // Place the clip's own path rather than a moved copy:
                    // siblings clipped by one shape keep one path, so the
                    // renderer tessellates it once and draws their masks
                    // together. The clip outlives the transform scope.
                    out.push(PaintCommand::PushTransform {
                        transform: world_transform,
                    });
                    out.push(PaintCommand::PushClipPath {
                        path: path.clone(),
                        fill_rule: *fill_rule,
                        coverage: *coverage,
                        isolation: self.clip_isolation(id, *coverage),
                    });
                    out.push(PaintCommand::PopTransform);
                } else {
                    out.push(self.clip_command(id, &kind, world_transform));
                }
                let walk = self.slots.walk();
                self.slots.narrow_clip(clip, shape_bounds);
                self.flatten_children(id, world_transform, next_clip, out);
                self.slots.restore(walk);
                out.push(PaintCommand::PopClip);
            }
            LayerKind::ImageOpacity { alpha } => {
                out.push(PaintCommand::PushImageOpacity { alpha });
                self.visit_children(id, false, |tree, child| {
                    tree.flatten_layer(child, world_transform, clip, out)
                });
                out.push(PaintCommand::PopEffect);
            }
            LayerKind::Opacity { alpha } => {
                let invisible = opacity_is_transparent(alpha);
                if !invisible && self.debug_disable_opacity_layers() {
                    self.visit_children(id, false, |tree, child| {
                        tree.flatten_layer(child, world_transform, clip, out);
                    });
                    return;
                }
                if !self.recording_layer_image && !invisible && alpha < 1. {
                    self.opacity_sources.insert(id);
                }
                let bounds = if invisible {
                    Rect::from_origin_size(Offset::ZERO, Size::ZERO)
                } else {
                    self.effect_source_bounds_with_clip(id, world_transform, clip)
                        .unwrap_or_else(|| Rect::from_origin_size(Offset::ZERO, Size::ZERO))
                };
                // Keep the command marker and layer identity for retained
                // diagnostics, but send no source draw work for zero alpha.
                let walk = self.slots.walk();
                let slot = if invisible || self.slots.is_empty() {
                    None
                } else {
                    let mut unchanged = clip;
                    self.begin_slot(id, world_transform, &mut unchanged)
                };
                if let Some((slot, kind, _)) = slot {
                    out.push(PaintCommand::PushSlot { slot, kind });
                }
                out.push(PaintCommand::PushOpacity {
                    layer: id,
                    alpha: if invisible { 0.0 } else { alpha },
                    generation: if invisible {
                        0
                    } else {
                        self.subtree_generation(id)
                    },
                    bounds,
                });
                if !invisible {
                    self.visit_children(id, false, |tree, child| {
                        tree.flatten_layer(child, world_transform, clip, out)
                    });
                }
                out.push(PaintCommand::PopOpacity);
                if slot.is_some() {
                    out.push(PaintCommand::PopSlot);
                    self.slots.end_slot(id, walk);
                }
            }
            LayerKind::Blur {
                blur,
                profile,
                tile_mode,
                sample_bounds,
            } => {
                let mapped = if sample_bounds.is_some() {
                    Some(blur.after_bounded_placement(world_transform))
                } else {
                    blur.after_axis_aligned_placement(world_transform)
                };
                let placement = (mapped.is_none() && tile_mode == crate::TileMode::Decal)
                    .then(|| self.matrix_stage(id, world_transform));
                let blur = mapped.unwrap_or(blur);
                let bounds = self
                    .effect_source_bounds(id, world_transform)
                    .unwrap_or_else(|| Rect::from_origin_size(Offset::ZERO, Size::ZERO));
                let sample_bounds = sample_bounds.map(|rect| {
                    Arc::new(crate::BlurSampleBounds {
                        rect,
                        stage: self.matrix_stage(id, world_transform),
                    })
                });
                // The analytic rectangle is certified only for translated
                // masks. A transformed box may no longer be axis-aligned.
                let profile = if world_transform.is_translation() {
                    profile
                } else {
                    profile.without_rectangle()
                };
                let generation = if world_transform.is_translation() {
                    self.subtree_generation(id)
                } else {
                    let [a, b, c, d, _, _] = world_transform.coefficients();
                    let linear = Transform::from_coefficients([a, b, c, d, 0., 0.]);
                    self.subtree_generation(id) ^ transform_generation(linear)
                };
                out.push(PaintCommand::PushBlur {
                    layer: id,
                    blur,
                    profile,
                    tile_mode,
                    sample_bounds,
                    placement,
                    generation,
                    bounds,
                });
                // The clip applies after filtering. It cannot discard the
                // source pixels whose Gaussian support reaches inside it.
                let source_clip = if blur.sigma_x <= f32::EPSILON && blur.sigma_y <= f32::EPSILON {
                    clip
                } else {
                    None
                };
                self.visit_children(id, false, |tree, child| {
                    tree.flatten_layer(child, world_transform, source_clip, out)
                });
                out.push(PaintCommand::PopEffect);
            }
            LayerKind::ViewportStretch {
                axis,
                strength,
                size,
            } => {
                let Some(bounds) = active_stretch_viewport(strength, size) else {
                    self.visit_children(id, false, |tree, child| {
                        tree.flatten_layer(child, world_transform, clip, out)
                    });
                    return;
                };
                if world_transform.inverse().is_none() {
                    return;
                }
                let projection = self.matrix_stage(id, world_transform);
                out.push(PaintCommand::PushViewportStretch {
                    layer: id,
                    axis,
                    strength,
                    projection,
                    generation: self.subtree_generation(id),
                    bounds,
                });
                let saved_projection = self.raster_to_world;
                self.raster_to_world = Some(
                    saved_projection
                        .unwrap_or(Transform::IDENTITY)
                        .then(world_transform),
                );
                self.visit_children(id, false, |tree, child| {
                    tree.flatten_layer(child, Transform::IDENTITY, Some(bounds), out)
                });
                self.raster_to_world = saved_projection;
                out.push(PaintCommand::PopEffect);
            }
            LayerKind::Morphology { filter } => {
                if !filter.is_active() {
                    self.visit_children(id, false, |tree, child| {
                        tree.flatten_layer(child, world_transform, clip, out)
                    });
                    return;
                }
                let (stage, projection) = filter.raster_space(world_transform);
                let saved_projection = self.raster_to_world;
                if let Some(projection) = projection {
                    self.raster_to_world = Some(
                        saved_projection
                            .unwrap_or(Transform::IDENTITY)
                            .then(projection),
                    );
                }
                if let Some(bounds) = self.effect_source_bounds(id, stage) {
                    let projection = projection.map(|p| self.matrix_stage(id, p));
                    let mut generation = self.subtree_generation(id);
                    if projection.is_some() {
                        let [x, _, _, y, _, _] = stage.coefficients();
                        generation ^= x.to_bits().rotate_left(11) ^ y.to_bits().rotate_left(31);
                    }
                    out.push(PaintCommand::PushMorphology {
                        layer: id,
                        filter,
                        stage: Arc::new(stage),
                        projection,
                        generation,
                        bounds,
                    });
                    // The parent clip applies to the filtered result. Source
                    // pixels outside it can still dilate into the clip.
                    self.visit_children(id, false, |tree, child| {
                        tree.flatten_layer(child, stage, None, out)
                    });
                    out.push(PaintCommand::PopEffect);
                }
                self.raster_to_world = saved_projection;
            }
            LayerKind::DropShadow { shadow } => {
                let bounds = (shadow.color.alpha != 0)
                    .then(|| self.subtree_bounds(id, world_transform))
                    .flatten()
                    .filter(|bounds| bounds.size.width > 0. && bounds.size.height > 0.);
                if let Some(bounds) = bounds {
                    out.push(PaintCommand::PushDropShadow {
                        layer: id,
                        shadow,
                        generation: self.subtree_generation(id),
                        bounds,
                    });
                }
                if bounds.is_some() || !shadow.shadow_only {
                    self.visit_children(id, false, |tree, child| {
                        tree.flatten_layer(child, world_transform, clip, out)
                    });
                }
                if bounds.is_some() {
                    out.push(PaintCommand::PopEffect);
                }
            }
            LayerKind::ColorFilter { filter } => {
                if layer.color_filter_source_bounded {
                    out.push(PaintCommand::PushImageColorFilter { filter });
                } else {
                    let bounds = self
                        .effect_source_bounds(id, world_transform)
                        .unwrap_or_else(|| Rect::from_origin_size(Offset::ZERO, Size::ZERO));
                    out.push(PaintCommand::PushColorFilter {
                        layer: id,
                        filter,
                        generation: self.subtree_generation(id),
                        bounds,
                    });
                }
                self.visit_children(id, false, |tree, child| {
                    tree.flatten_layer(child, world_transform, clip, out)
                });
                out.push(PaintCommand::PopEffect);
            }
            LayerKind::Blend { mode } => {
                let bounds = self
                    .effect_source_bounds(id, world_transform)
                    .unwrap_or_else(|| Rect::from_origin_size(Offset::ZERO, Size::ZERO));
                out.push(PaintCommand::PushBlend {
                    layer: id,
                    mode,
                    generation: self.subtree_generation(id),
                    bounds,
                });
                self.visit_children(id, false, |tree, child| {
                    tree.flatten_layer(child, world_transform, clip, out)
                });
                out.push(PaintCommand::PopEffect);
            }
            LayerKind::ShaderMask {
                shader,
                blend_mode,
                mask_size,
                mask_transform,
            } => {
                let bounds = self
                    .subtree_bounds(id, world_transform)
                    .unwrap_or_else(|| Rect::from_origin_size(Offset::ZERO, Size::ZERO));
                if !bounds.size.width.is_finite()
                    || !bounds.size.height.is_finite()
                    || bounds.size.width <= 0.
                    || bounds.size.height <= 0.
                {
                    return;
                }
                let mask_transform = if world_transform == Transform::IDENTITY {
                    mask_transform
                } else {
                    self.matrix_stage(id, world_transform.then(*mask_transform))
                };
                out.push(PaintCommand::PushShaderMask {
                    layer: id,
                    shader,
                    blend_mode,
                    mask_size,
                    mask_transform,
                    generation: self.subtree_generation(id),
                    bounds,
                });
                self.visit_children(id, false, |tree, child| {
                    tree.flatten_layer(child, world_transform, clip, out)
                });
                out.push(PaintCommand::PopEffect);
            }
            LayerKind::BackdropFilter {
                effect,
                blend_mode,
                enabled,
                backdrop_key,
            } => {
                if !effect.is_active(enabled) {
                    self.visit_children(id, false, |tree, child| {
                        tree.flatten_layer(child, world_transform, clip, out)
                    });
                    return;
                }
                let bounds = self
                    .subtree_bounds(id, world_transform)
                    .unwrap_or_else(|| Rect::from_origin_size(Offset::ZERO, Size::ZERO));
                // A Gaussian needs the linear placement even when it takes
                // the optimized blur-only path. Pure offsets do not change
                // its kernel; matrix and configured filters can use them.
                let uses_placement = !world_transform.is_translation()
                    || effect.matrix.is_some()
                    || effect.image_filter.is_some();
                let stage = (uses_placement && world_transform != Transform::IDENTITY)
                    .then(|| self.matrix_stage(id, world_transform));
                out.push(PaintCommand::PushBackdropFilter {
                    layer: id,
                    effect,
                    blend_mode,
                    enabled,
                    stage,
                    backdrop_key,
                    generation: self.subtree_generation(id),
                    bounds,
                });
                self.visit_children(id, false, |tree, child| {
                    tree.flatten_layer(child, world_transform, clip, out)
                });
                out.push(PaintCommand::PopEffect);
            }
            LayerKind::AnnotatedRegion { .. } => {
                self.visit_children(id, false, |tree, child| {
                    tree.flatten_layer(child, world_transform, clip, out)
                });
            }
            LayerKind::Leader { offset, .. } => {
                // Publication already ran in the dedicated pass above; the
                // flatten walk only positions children here.
                let next = leader_world_transform(world_transform, offset);
                self.visit_children(id, false, |tree, child| {
                    tree.flatten_layer(child, next, clip, out)
                });
            }
            LayerKind::Follower(follower) => {
                let Some(next_transform) = self.follower_transform(world_transform, &follower)
                else {
                    return;
                };
                self.visit_children(id, false, |tree, child| {
                    tree.flatten_layer(child, next_transform, clip, out)
                });
            }
        }
    }
    /// Unpublish layers outside the new scene without revoking a different
    /// publisher that happens to share a link. A replacement root may be
    /// inside the old branch; its still-attached subtree is not detached.
    fn clear_detached_leader_links(&self, id: LayerId) {
        let mut pending = vec![id];
        while let Some(id) = pending.pop() {
            if self.root == Some(id) {
                continue;
            }
            let Some(layer) = self.layers.get(id.0) else {
                continue;
            };
            if let LayerKind::Leader {
                link, publisher, ..
            } = &layer.kind
            {
                link.clear_if_owned_by(publisher);
            }
            pending.extend_from_slice(&layer.children);
        }
    }

    // A retained subtree can become the scene root while still attached
    // to a former parent. Its publication frame begins at that root.
    fn scene_parent(&self, id: LayerId) -> Option<LayerId> {
        if Some(id) == self.root {
            return None;
        }
        self.layers.get(id.0)?.parent
    }

    /// Whether a leader is enclosed by a follower of the same link.
    /// Acyclic forward links between siblings are intentionally supported.
    #[must_use]
    pub fn has_enclosed_linked_leader(&self) -> bool {
        #[cfg(debug_assertions)]
        {
            self.leader_inside_follower
        }
        #[cfg(not(debug_assertions))]
        {
            false
        }
    }

    /// Whether this scene still has distinct attached leaders using the
    /// same link in debug builds. Intra-frame handoffs are checked only
    /// after the latest retained topology has been published.
    #[must_use]
    pub fn has_duplicate_leader_link(&self) -> bool {
        #[cfg(debug_assertions)]
        {
            self.leader_layers > 1 && self.duplicate_leader_link
        }
        #[cfg(not(debug_assertions))]
        {
            false
        }
    }

    /// Republishes leader links from current layer state for readers that
    /// run before `flatten` (notably semantic collection, which the frame
    /// runs pre-paint). Same pass `flatten` runs, so follower visibility
    /// reflects this frame's layout instead of the previous paint;
    /// genuinely hidden leaders still stay unpublished. Idempotent.
    pub fn publish_leader_links(&mut self) {
        #[cfg(debug_assertions)]
        {
            self.leader_inside_follower = false;
            self.duplicate_leader_link = false;
        }
        if self.leader_layers == 0 {
            return;
        }
        if let Some(root) = self.root {
            self.publish_resolved_leaders(root);
        }
    }
    /// Publishes every reachable leader in dependency order: a leader
    /// nested under linked followers resolves through the same follower
    /// projection the flatten walk uses, so nested publications land in
    /// the resolved frame rather than the layout frame. Leaders are
    /// attempted once each in paint order with cycle-guarded recursion,
    /// so chains and cycles always terminate; the first resolvable
    /// leader per link wins and anything culled or cyclic stays
    /// unpublished for its followers to treat as unlinked.
    fn publish_resolved_leaders(&mut self, root: LayerId) {
        self.diagnostics.leader_publish_passes += 1;
        let mut pass = self.leader_pass.take().unwrap_or_default();
        if !pass.collected {
            self.collect_leaders(root, &mut pass);
            pass.collected = true;
        }
        for (_, link) in &pass.leaders {
            link.clear_publication(&self.scope);
        }
        #[cfg(debug_assertions)]
        if pass.leaders.len() > 1 {
            self.duplicate_leader_link = pass
                .leaders
                .iter()
                .any(|(_, link)| !pass.seen.insert(Rc::as_ptr(&link.0)));
            pass.seen.clear();
        }
        #[cfg(debug_assertions)]
        if !self.followers.is_empty() {
            self.leader_inside_follower = pass.leaders.iter().any(|(leader, link)| {
                let mut parent = self.scene_parent(*leader);
                while let Some(id) = parent {
                    if self.layers.get(id.0).is_some_and(|ancestor| {
                        matches!(
                            &ancestor.kind,
                            LayerKind::Follower(follower) if &follower.link == link
                        )
                    }) {
                        return true;
                    }
                    parent = self.scene_parent(id);
                }
                false
            });
        }
        for index in 0..pass.leaders.len() {
            self.diagnostics.leaders_published +=
                self.ensure_published(pass.leaders[index].0, &mut pass) as u64;
        }
        pass.states.clear();
        self.leader_pass = Some(pass);
    }

    /// Drops the collected leader list after a change to which leaders are
    /// reachable, to their paint order or to their links.
    fn forget_leader_order(&mut self) {
        if let Some(pass) = &mut self.leader_pass {
            pass.leaders.clear();
            pass.collected = false;
        }
    }

    /// Fills [`LeaderPass::leaders`] with the leaders below `root`, in paint
    /// order.
    fn collect_leaders(&self, root: LayerId, pass: &mut LeaderPass) {
        pass.leaders.clear();
        // Free until publication starts, so its capacity holds the walk.
        let pending = &mut pass.chain;
        pending.clear();
        pending.push(root);
        while let Some(id) = pending.pop() {
            let Some(layer) = self.layers.get(id.0) else {
                continue;
            };
            if let LayerKind::Leader { link, .. } = &layer.kind {
                pass.leaders.push((id, link.clone()));
            }
            pending.extend(layer.children.iter().rev());
        }
    }

    fn ensure_published(&self, id: LayerId, pass: &mut LeaderPass) -> bool {
        match pass.states.get(&id) {
            Some(PublishState::Published) => return true,
            Some(PublishState::Unresolvable) => return false,
            // A dependency cycle: the revisit reports failure so the
            // depender treats the link as currently unlinked. The outer
            // attempt still finishes and overwrites this marker with its
            // own outcome, so a leader whose only dependent is itself
            // resolves through the unlinked-follower rule below.
            Some(PublishState::InProgress) => {
                pass.states.insert(id, PublishState::Unresolvable);
                return false;
            }
            None => {}
        }
        pass.states.insert(id, PublishState::InProgress);
        // A nested follower can resolve another leader while walking
        // this chain. Each call owns just its suffix, even on a cull.
        let base = pass.chain.len();
        let world = self.leader_context(id, pass);
        pass.chain.truncate(base);
        if let Some(world) = world {
            let layer = self
                .layers
                .get(id.0)
                .expect("collected leader is still live");
            let LayerKind::Leader {
                link,
                publisher,
                size,
                ..
            } = &layer.kind
            else {
                unreachable!("only leaders are collected for publication")
            };
            link.publish(
                &self.scope,
                publisher.clone(),
                world,
                *size,
                layer.generation,
            );
        }
        let published = world.is_some();
        pass.states.insert(
            id,
            if published {
                PublishState::Published
            } else {
                PublishState::Unresolvable
            },
        );
        published
    }
    /// Resolves one leader's publication frame by folding its ancestor
    /// chain with the same rules the flatten walk applies: transforms
    /// compose, followers resolve through the shared projection (ensuring
    /// their links' winners first), showing-but-unlinked followers keep
    /// the parent frame, and anything the flatten walk would cull —
    /// hidden followers, emptied clips, singular inversions — resolves
    /// to nothing so the leader stays unpublished exactly where flatten
    /// would never visit it.
    fn leader_context(&self, id: LayerId, pass: &mut LeaderPass) -> Option<Transform> {
        let base = pass.chain.len();
        let mut current = Some(id);
        while let Some(node) = current {
            pass.chain.push(node);
            current = self.scene_parent(node);
        }
        let mut world = Transform::IDENTITY;
        let mut clip: Option<Rect> = None;
        for index in (base..pass.chain.len()).rev() {
            let node = pass.chain[index];
            let layer = self.layers.get(node.0)?;
            match &layer.kind {
                LayerKind::Transform { transform, .. } => {
                    world = world.then(*transform);
                    if !world.has_drawable_area() {
                        return None;
                    }
                }
                LayerKind::ProjectiveTransform { matrix, .. } => {
                    // Links still carry affine scene placement; a projection
                    // must not publish a bogus flat anchor.
                    world = world.then(projective::visible_affine(**matrix)?);
                }
                // Zero effective alpha skips painting the subtree. A retained
                // but invisible leader cannot keep an unrelated follower live.
                LayerKind::Opacity { alpha } if opacity_is_transparent(*alpha) => return None,
                LayerKind::Leader { offset, .. } => {
                    world = leader_world_transform(world, *offset);
                }
                LayerKind::Follower(follower) => {
                    let link = &follower.link;
                    if self.leader_placement(link).is_none() {
                        // Publish the dependency first: a nested leader
                        // waits for its ancestor follower's link, trying
                        // candidates in paint order until one publishes.
                        for dependency in 0..pass.leaders.len() {
                            if pass.leaders[dependency].1 == *link {
                                let leader = pass.leaders[dependency].0;
                                let depth = self.descend();
                                if self.stack_is_due() {
                                    self.regrow(|| self.ensure_published(leader, pass));
                                } else {
                                    self.ensure_published(leader, pass);
                                }
                                self.ascend(depth);
                                if self.leader_placement(link).is_some() {
                                    break;
                                }
                            }
                        }
                    }
                    match self.leader_placement(link) {
                        Some(_) => {
                            world = self.follower_transform(world, follower)?;
                        }
                        None if follower.show_when_unlinked => {}
                        None => return None,
                    }
                }
                LayerKind::ClipRect { .. }
                | LayerKind::ClipRRect { .. }
                | LayerKind::ClipOval { .. }
                | LayerKind::ClipRSuperellipse { .. }
                | LayerKind::ClipPath { .. } => {
                    if self.debug_disable_clip_layers() {
                        continue;
                    }
                    let shape = clip_world_bounds(&layer.kind, world)?;
                    clip = match clip {
                        Some(active) => active.intersection(shape),
                        None => Some(shape),
                    };
                    // An emptied clip culls the subtree: flatten never
                    // visits leaders beneath it, so neither does this pass.
                    clip?;
                }
                _ => {}
            }
        }
        Some(world)
    }
    fn follower_transform(
        &self,
        world_transform: Transform,
        follower: &FollowerLayer,
    ) -> Option<Transform> {
        let FollowerLayer {
            link,
            show_when_unlinked,
            offset,
            target_anchor,
            follower_anchor,
            size,
        } = follower;
        let Some((leader_transform, leader_size)) = self.leader_placement(link) else {
            return show_when_unlinked.then_some(world_transform);
        };
        // Flutter cannot resolve the link through a degenerate follower
        // path. Once that path is invertible it cancels out in world space.
        world_transform.inverse()?;
        let world = resolve_linked_follower_world_transform(
            leader_transform,
            leader_size,
            *target_anchor,
            *size,
            *follower_anchor,
            *offset,
        );
        if let Some(projection) = self.raster_to_world {
            Some(projection.inverse()?.then(world))
        } else {
            Some(world)
        }
    }
    /// Starts a flatten walk: the tree holds still until `memo_pass` is
    /// reset, so subtree results computed during it may be reused.
    fn begin_memo_pass(&mut self) {
        self.memo_passes = self
            .memo_passes
            .checked_add(1)
            .expect("flatten passes exhausted");
        self.memo_pass = self.memo_passes;
    }

    /// The stamp of a memo computed now.
    fn memo_stamp(&self) -> MemoStamp {
        MemoStamp {
            pass: self.memo_pass,
            flatten: self.reuse.kept_flatten(),
        }
    }

    /// Whether a memo `layer` holds from `computed` still holds in this walk:
    /// it was computed in this walk, or kept by a flatten after the last
    /// change below `layer`.
    fn memo_valid(&self, layer: &Layer, computed: MemoStamp) -> bool {
        computed.pass == self.memo_pass || self.reuse.keeps(computed.flatten, layer.changed_at)
    }

    fn subtree_generation(&self, id: LayerId) -> u64 {
        let Some(layer) = self.layers.get(id.0) else {
            return 0;
        };
        let seed = layer.generation.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        // A leaf has no child contribution: computing its key is cheaper
        // than a lookup and never needs to allocate a memo page.
        if layer.children.is_empty() {
            return seed;
        }
        let pass = self.memo_pass;
        if pass != 0
            && let Some((computed, generation)) = self.generation_memos.get(id)
            && self.memo_valid(layer, computed)
        {
            return generation;
        }
        if self.stack_is_due() {
            return self.regrow(|| self.subtree_generation(id));
        }
        let depth = self.descend();
        let generation = self.children_generation(id, seed);
        self.ascend(depth);
        if pass != 0 {
            self.generation_memos
                .set(id, (self.memo_stamp(), generation));
        }
        generation
    }

    fn children_generation(&self, id: LayerId, mut value: u64) -> u64 {
        let Some(layer) = self.layers.get(id.0) else {
            return value;
        };
        for child in &layer.children {
            // An opacity layer's own alpha is intentionally excluded from
            // its cache key: changing it only changes the final composite.
            // When that layer is nested inside another isolated group,
            // however, its composite is part of the parent's pixels. Include
            // the child's alpha at this boundary so an inner fade invalidates
            // the outer group's cached texture without invalidating the
            // inner group's own content target.
            if let Some(child_layer) = self.layers.get(child.0)
                && let LayerKind::Opacity { alpha } | LayerKind::ProjectiveBandGroup { alpha, .. } =
                    &child_layer.kind
            {
                // An enclosing effect must not reuse its old source after
                // the diagnostic switch changes the child's blend.
                let displayed_alpha =
                    if self.debug_disable_opacity_layers() && !opacity_is_transparent(*alpha) {
                        1.0
                    } else {
                        *alpha
                    };
                value = value.rotate_left(11) ^ u64::from(displayed_alpha.to_bits());
            }
            if let Some(child_layer) = self.layers.get(child.0) {
                if let LayerKind::ImageOpacity { alpha } = &child_layer.kind {
                    value = value.rotate_left(11) ^ u64::from(alpha.to_bits());
                }
                match &child_layer.kind {
                    LayerKind::Blur {
                        blur,
                        profile,
                        tile_mode,
                        sample_bounds,
                    } => {
                        value = value.rotate_left(13)
                            ^ u64::from(blur.sigma_x.to_bits())
                            ^ u64::from(blur.sigma_y.to_bits()).rotate_left(17)
                            ^ (*tile_mode as u64).rotate_left(41)
                            ^ (*profile as u64).rotate_left(53);
                        if let Some(rect) = sample_bounds {
                            value ^= 0x45a_13c1_4a0b_7d2b;
                            for (i, v) in [
                                rect.origin.x,
                                rect.origin.y,
                                rect.size.width,
                                rect.size.height,
                            ]
                            .into_iter()
                            .enumerate()
                            {
                                value ^= u64::from(v.to_bits()).rotate_left(i as u32 * 13 + 5);
                            }
                        }
                    }
                    LayerKind::ViewportStretch {
                        axis,
                        strength,
                        size,
                    } => {
                        value = value.rotate_left(13)
                            ^ u64::from(u32::from(matches!(axis, Axis::Vertical)))
                            ^ u64::from(strength.to_bits()).rotate_left(8)
                            ^ u64::from(size.width.to_bits()).rotate_left(23)
                            ^ u64::from(size.height.to_bits()).rotate_left(39);
                    }
                    LayerKind::Morphology { filter } => {
                        value = value.rotate_left(13)
                            ^ ((filter.op as u64 + 1) << 48)
                            ^ u64::from(filter.radius_x.to_bits())
                            ^ u64::from(filter.radius_y.to_bits()).rotate_left(17);
                    }
                    LayerKind::DropShadow { shadow } => {
                        value = value.rotate_left(13)
                            ^ u64::from(shadow.offset.x.to_bits())
                            ^ u64::from(shadow.offset.y.to_bits()).rotate_left(7)
                            ^ u64::from(shadow.sigma_x.to_bits()).rotate_left(17)
                            ^ u64::from(shadow.sigma_y.to_bits()).rotate_left(23)
                            ^ u64::from(shadow.color.red)
                            ^ (u64::from(shadow.color.green) << 8)
                            ^ (u64::from(shadow.color.blue) << 16)
                            ^ (u64::from(shadow.color.alpha) << 24)
                            ^ (u64::from(shadow.glyph_clear_mask) << 39)
                            ^ (u64::from(shadow.shadow_only) << 40);
                    }
                    LayerKind::ColorFilter { filter } => {
                        value ^= u64::from(child_layer.color_filter_source_bounded) << 32;
                        for (index, bits) in filter.to_matrix().map(f32::to_bits).iter().enumerate()
                        {
                            value ^= u64::from(*bits).rotate_left((index as u32 % 31) + 1);
                        }
                        let ([stage, mode], color) = filter.stage().encoded();
                        value = value.rotate_left(13) ^ u64::from(stage) ^ (u64::from(mode) << 8);
                        for (index, channel) in color.iter().enumerate() {
                            value ^= u64::from(channel.to_bits()).rotate_left(index as u32 * 7 + 3);
                        }
                    }
                    LayerKind::Blend { mode } => {
                        value = value.rotate_left(13) ^ u64::from(mode.code());
                    }
                    LayerKind::ShaderMask {
                        shader,
                        blend_mode,
                        mask_size,
                        mask_transform,
                    } => {
                        value = value.rotate_left(13)
                            ^ brush_generation(shader)
                            ^ u64::from(blend_mode.code())
                            ^ u64::from(mask_size.width.to_bits()).rotate_left(9)
                            ^ u64::from(mask_size.height.to_bits()).rotate_left(15)
                            ^ transform_generation(**mask_transform);
                    }
                    LayerKind::BackdropFilter {
                        effect,
                        blend_mode,
                        enabled,
                        backdrop_key: _,
                    } => {
                        let BackdropEffect {
                            blur,
                            matrix,
                            image_filter,
                        } = &**effect;
                        value = value.rotate_left(13)
                            ^ u64::from(blur.sigma_x.to_bits())
                            ^ u64::from(blur.sigma_y.to_bits()).rotate_left(7)
                            ^ u64::from(blend_mode.code())
                            ^ u64::from(*enabled as u8);
                        if let Some(matrix) = matrix {
                            value ^= transform_generation(*matrix).rotate_left(21);
                        }
                        if let Some(filter) = image_filter {
                            value ^= image_filter_generation(filter).rotate_left(27);
                        }
                    }
                    LayerKind::AnnotatedRegion {
                        annotation: _,
                        sized,
                        size,
                    } => {
                        value = value.rotate_left(13)
                            ^ u64::from(*sized as u8)
                            ^ u64::from(size.width.to_bits()).rotate_left(9)
                            ^ u64::from(size.height.to_bits()).rotate_left(15);
                    }
                    LayerKind::Leader { size, offset, .. } => {
                        // Not where its link publishes it: that moves
                        // followers, never what the leader itself draws.
                        value = value.rotate_left(13)
                            ^ u64::from(size.width.to_bits()).rotate_left(9)
                            ^ u64::from(size.height.to_bits()).rotate_left(15)
                            ^ u64::from(offset.x.to_bits()).rotate_left(21)
                            ^ u64::from(offset.y.to_bits()).rotate_left(28);
                    }
                    LayerKind::Follower(follower) => {
                        value = value.rotate_left(13)
                            ^ follower.link.source_generation_in(&self.scope)
                            ^ u64::from(follower.show_when_unlinked as u8)
                            ^ u64::from(follower.offset.x.to_bits())
                            ^ u64::from(follower.offset.y.to_bits()).rotate_left(7)
                            ^ u64::from(follower.target_anchor.x.to_bits()).rotate_left(13)
                            ^ u64::from(follower.target_anchor.y.to_bits()).rotate_left(17)
                            ^ u64::from(follower.follower_anchor.x.to_bits()).rotate_left(21)
                            ^ u64::from(follower.follower_anchor.y.to_bits()).rotate_left(25)
                            ^ u64::from(follower.size.width.to_bits()).rotate_left(29)
                            ^ u64::from(follower.size.height.to_bits()).rotate_left(31);
                    }
                    _ => {}
                }
            }
            value = value.rotate_left(7) ^ self.subtree_generation(*child);
        }
        value
    }
    fn subtree_bounds(&self, id: LayerId, world_transform: Transform) -> Option<Rect> {
        if self.stack_is_due() {
            return self.regrow(|| self.subtree_bounds(id, world_transform));
        }
        let layer = self.layers.get(id.0)?;
        let children_at = |world: Transform| {
            let depth = self.descend();
            let bounds = join_bounds(
                layer
                    .children
                    .iter()
                    .filter_map(|child| self.subtree_bounds(*child, world)),
            );
            self.ascend(depth);
            bounds
        };
        match &layer.kind {
            LayerKind::Picture { bounds, .. } => world_transform.try_transform_rect_bbox(*bounds),
            LayerKind::Transform {
                transform: local, ..
            } => {
                let world = world_transform.then(*local);
                if !world.has_drawable_area() {
                    return None;
                }
                children_at(world)
            }
            LayerKind::ProjectiveTransform { matrix, pieces } => Self::projective_pieces_bounds(
                **matrix,
                pieces.as_deref(),
                world_transform,
                children_at(world_transform)?,
            ),
            LayerKind::ClipRect { .. }
            | LayerKind::ClipRRect { .. }
            | LayerKind::ClipOval { .. }
            | LayerKind::ClipRSuperellipse { .. }
            | LayerKind::ClipPath { .. } => {
                if self.debug_disable_clip_layers() {
                    return children_at(world_transform);
                }
                let clip = clip_world_bounds(&layer.kind, world_transform)?;
                children_at(world_transform)?.intersection(clip)
            }
            LayerKind::Opacity { alpha } if opacity_is_transparent(*alpha) => None,
            LayerKind::Leader { offset, .. } => {
                children_at(leader_world_transform(world_transform, *offset))
            }
            LayerKind::Follower(follower) => {
                children_at(self.follower_transform(world_transform, follower)?)
            }
            LayerKind::Opacity { .. }
            | LayerKind::ImageOpacity { .. }
            | LayerKind::ProjectiveBandGroup { .. }
            | LayerKind::Blur { .. }
            | LayerKind::Morphology { .. }
            | LayerKind::ViewportStretch { .. }
            | LayerKind::DropShadow { .. }
            | LayerKind::ColorFilter { .. }
            | LayerKind::Blend { .. }
            | LayerKind::ShaderMask { .. }
            | LayerKind::BackdropFilter { .. }
            | LayerKind::AnnotatedRegion { .. } => children_at(world_transform),
        }
    }

    // The source of an isolated group is its children's already-composited
    // output, including effects that paint outside their input geometry.
    fn effect_source_bounds(&self, id: LayerId, world_transform: Transform) -> Option<Rect> {
        self.effect_source_bounds_with_clip(id, world_transform, None)
    }

    fn effect_source_bounds_with_clip(
        &self,
        id: LayerId,
        world_transform: Transform,
        clip: Option<Rect>,
    ) -> Option<Rect> {
        if self.stack_is_due() {
            return self.regrow(|| self.effect_source_bounds_with_clip(id, world_transform, clip));
        }
        let layer = self.layers.get(id.0)?;
        let depth = self.descend();
        let bounds = join_bounds(
            layer
                .children
                .iter()
                .filter_map(|child| self.visual_subtree_bounds(*child, world_transform, clip)),
        );
        self.ascend(depth);
        bounds
    }

    fn visual_subtree_bounds(
        &self,
        id: LayerId,
        world_transform: Transform,
        clip: Option<Rect>,
    ) -> Option<Rect> {
        let layer = self.layers.get(id.0)?;
        let pass = self.memo_pass;
        if pass == 0 {
            return self.compute_visual_subtree_bounds(id, layer, world_transform, clip);
        }
        if let Some(BoundsMemo {
            stamp: computed,
            world,
            clip: memo_clip,
            result: bounds,
        }) = self.bounds_memos.get(id)
            && world == world_transform
            && memo_clip == clip
            && self.memo_valid(layer, computed)
        {
            return bounds;
        }
        let bounds = self.compute_visual_subtree_bounds(id, layer, world_transform, clip);
        self.bounds_memos.set(
            id,
            BoundsMemo {
                stamp: self.memo_stamp(),
                world: world_transform,
                clip,
                result: bounds,
            },
        );
        bounds
    }

    fn compute_visual_subtree_bounds(
        &self,
        id: LayerId,
        layer: &Layer,
        world_transform: Transform,
        clip: Option<Rect>,
    ) -> Option<Rect> {
        let child_bounds_at_clip =
            |transform: Transform, clip| self.effect_source_bounds_with_clip(id, transform, clip);
        let child_bounds = |transform| child_bounds_at_clip(transform, clip);
        match &layer.kind {
            LayerKind::Picture { bounds, .. } => world_transform.try_transform_rect_bbox(*bounds),
            LayerKind::Transform {
                transform: local, ..
            } => {
                let world = world_transform.then(*local);
                if !world.has_drawable_area() {
                    return None;
                }
                child_bounds(world)
            }
            LayerKind::ProjectiveTransform { matrix, pieces } => Self::projective_pieces_bounds(
                **matrix,
                pieces.as_deref(),
                world_transform,
                child_bounds(world_transform)?,
            ),
            LayerKind::ClipRect { .. }
            | LayerKind::ClipRRect { .. }
            | LayerKind::ClipOval { .. }
            | LayerKind::ClipRSuperellipse { .. }
            | LayerKind::ClipPath { .. } => {
                if self.debug_disable_clip_layers() {
                    return child_bounds(world_transform);
                }
                let world = clip_world_bounds(&layer.kind, world_transform)?;
                let visible = match clip {
                    Some(active) => active.intersection(world)?,
                    None => world,
                };
                child_bounds_at_clip(world_transform, Some(visible))?.intersection(visible)
            }
            LayerKind::Opacity { alpha } if opacity_is_transparent(*alpha) => None,
            LayerKind::BackdropFilter {
                effect, enabled, ..
            } if effect.is_active(*enabled) => {
                // Backdrops paint the receiving clip even when they have no
                // child draw there. Child picture bounds alone are too small.
                clip.or_else(|| child_bounds(world_transform))
            }
            LayerKind::Opacity { .. }
            | LayerKind::ImageOpacity { .. }
            | LayerKind::ProjectiveBandGroup { .. }
            | LayerKind::ColorFilter { .. }
            | LayerKind::Blend { .. }
            | LayerKind::ShaderMask { .. }
            | LayerKind::BackdropFilter { .. }
            | LayerKind::AnnotatedRegion { .. } => child_bounds(world_transform),
            LayerKind::Leader { offset, .. } => {
                child_bounds(leader_world_transform(world_transform, *offset))
            }
            LayerKind::Blur {
                blur,
                sample_bounds,
                tile_mode,
                ..
            } => {
                let support = if sample_bounds.is_some() {
                    blur.after_bounded_placement(world_transform)
                } else {
                    blur.after_axis_aligned_placement(world_transform)
                        .unwrap_or_else(|| {
                            if *tile_mode == crate::TileMode::Decal {
                                blur.projected_support(world_transform)
                            } else {
                                *blur
                            }
                        })
                };
                child_bounds(world_transform)
                    .map(|bounds| blur_bounds(bounds, support.sigma_x, support.sigma_y))
            }
            LayerKind::ViewportStretch { strength, size, .. } => {
                match active_stretch_viewport(*strength, *size) {
                    Some(bounds) => world_transform.try_transform_rect_bbox(bounds),
                    None => child_bounds(world_transform),
                }
            }
            LayerKind::Morphology { filter } => child_bounds(world_transform)
                .map(|bounds| filter.visual_bounds(bounds, world_transform)),
            LayerKind::DropShadow { shadow } if shadow.shadow_only && shadow.color.alpha == 0 => {
                None
            }
            LayerKind::DropShadow { shadow } => child_bounds(world_transform).map(|bounds| {
                // A zero-area source cannot cast a shadow. Do not turn an
                // empty rectangle into positive GPU bounds by inflating it.
                if shadow.color.alpha == 0 || bounds.size.width <= 0. || bounds.size.height <= 0. {
                    bounds
                } else {
                    drop_shadow_bounds(bounds, shadow.offset, shadow.sigma_x, shadow.sigma_y)
                }
            }),
            LayerKind::Follower(follower) => {
                let next = self.follower_transform(world_transform, follower)?;
                child_bounds(next)
            }
        }
    }
    #[must_use]
    pub fn debug_tree(&self) -> String {
        let mut out = String::new();
        if let Some(root) = self.root {
            self.write_debug(root, 0, &mut out);
        }
        out
    }
    fn write_debug(&self, id: LayerId, depth: usize, out: &mut String) {
        with_recursive_tree_stack(|| {
            self.write_debug_at(id, None, depth, Transform::IDENTITY, None, out);
        });
    }
    fn write_debug_at(
        &self,
        id: LayerId,
        parent: Option<LayerId>,
        depth: usize,
        world_transform: Transform,
        clip: Option<Rect>,
        out: &mut String,
    ) {
        if self.stack_is_due() {
            return self
                .regrow(|| self.write_debug_at(id, parent, depth, world_transform, clip, out));
        }
        let Some(layer) = self.layers.get(id.0) else {
            return;
        };
        let indent = "  ".repeat(depth);
        if !world_transform.has_drawable_area() {
            let _ = writeln!(out, "{indent}subtree skipped: non-drawable transform");
            return;
        }
        let kind = match &layer.kind {
            LayerKind::Picture {
                bounds,
                display_list,
            } => {
                let commands = display_list.commands().len();
                let generation = layer.generation;
                if let Some(world) = world_transform.try_transform_rect_bbox(*bounds) {
                    format!(
                        "Picture(local_bounds={bounds:?}, world_bounds={world:?}, clip={clip:?}, commands={commands}, generation={generation})"
                    )
                } else {
                    format!(
                        "Picture(local_bounds={bounds:?}, non-drawable transform: unrepresentable bounds, commands={commands}, generation={generation})"
                    )
                }
            }
            LayerKind::Transform { transform, .. } => {
                format!(
                    "Transform(local={:?}, world={:?})",
                    transform,
                    world_transform.then(*transform)
                )
            }
            LayerKind::ProjectiveTransform { matrix, .. } => {
                format!("ProjectiveTransform({matrix:?})")
            }
            LayerKind::ProjectiveBandGroup { alpha, viewport } => {
                format!("ProjectiveBandGroup(alpha={alpha}, viewport={viewport:?})")
            }
            LayerKind::ClipRect { rect, .. } => format!(
                "ClipRect(local={rect:?}, world={:?})",
                world_transform
                    .try_transform_rect_bbox(*rect)
                    .unwrap_or_default()
            ),
            LayerKind::ClipRRect { rrect, .. } => format!(
                "ClipRRect(local={rrect:?}, world={:?})",
                world_transform
                    .try_transform_rect_bbox(rrect.rect)
                    .unwrap_or_default()
            ),
            LayerKind::ClipOval { rect, .. } => format!(
                "ClipOval(local={rect:?}, world={:?})",
                world_transform
                    .try_transform_rect_bbox(*rect)
                    .unwrap_or_default()
            ),
            LayerKind::ClipRSuperellipse { shape, .. } => format!(
                "ClipRSuperellipse(local={shape:?}, world={:?})",
                clip_world_bounds(&layer.kind, world_transform)
            ),
            LayerKind::ClipPath { path, .. } => format!(
                "ClipPath(local_bounds={:?}, world={:?})",
                path.tight_bounds(),
                clip_world_bounds(&layer.kind, world_transform)
            ),
            LayerKind::ImageOpacity { alpha } => format!("ImageOpacity(alpha={alpha:.3})"),
            LayerKind::Opacity { alpha } => format!(
                "Opacity(alpha={alpha:.3}, bounds={:?}, generation={})",
                (!opacity_is_transparent(*alpha))
                    .then(|| self.effect_source_bounds(id, world_transform))
                    .flatten(),
                self.subtree_generation(id)
            ),
            LayerKind::Blur { blur, .. } => format!(
                "Blur(sigma=({:.3},{:.3}), bounds={:?}, generation={})",
                blur.sigma_x,
                blur.sigma_y,
                self.subtree_bounds(id, world_transform),
                self.subtree_generation(id)
            ),
            LayerKind::ViewportStretch {
                axis,
                strength,
                size,
            } => format!("ViewportStretch(axis={axis:?}, strength={strength:.3}, size={size:?})"),
            LayerKind::Morphology { filter } => format!(
                "Morphology({filter:?}, bounds={:?}, generation={})",
                self.effect_source_bounds(id, world_transform),
                self.subtree_generation(id)
            ),
            LayerKind::DropShadow { shadow } => format!(
                "DropShadow(sigma=({:.3},{:.3}), offset={:?}, bounds={:?}, generation={})",
                shadow.sigma_x,
                shadow.sigma_y,
                shadow.offset,
                self.subtree_bounds(id, world_transform),
                self.subtree_generation(id)
            ),
            LayerKind::ColorFilter { filter } => format!(
                "ColorFilter(matrix={:?}, bounds={:?}, generation={})",
                filter.to_matrix(),
                self.effect_source_bounds(id, world_transform),
                self.subtree_generation(id)
            ),
            LayerKind::Blend { mode } => format!(
                "Blend(mode={mode:?}, bounds={:?}, generation={})",
                self.effect_source_bounds(id, world_transform),
                self.subtree_generation(id)
            ),
            LayerKind::ShaderMask {
                blend_mode,
                mask_size,
                ..
            } => format!(
                "ShaderMask(blend_mode={blend_mode:?}, mask_size={mask_size:?}, bounds={:?}, generation={})",
                self.subtree_bounds(id, world_transform),
                self.subtree_generation(id)
            ),
            LayerKind::BackdropFilter {
                effect,
                blend_mode,
                enabled,
                backdrop_key,
            } => format!(
                "BackdropFilter({}{}, blend_mode={blend_mode:?}, enabled={enabled}, bounds={:?}, generation={})",
                match (&effect.image_filter, effect.matrix) {
                    (Some(filter), _) => format!("filter={filter:?}"),
                    (None, Some(matrix)) => format!("matrix={matrix:?}"),
                    (None, None) => {
                        format!(
                            "sigma=({:.3},{:.3})",
                            effect.blur.sigma_x, effect.blur.sigma_y
                        )
                    }
                },
                backdrop_key.map_or_else(String::new, |key| format!(", key={key:?}")),
                self.subtree_bounds(id, world_transform),
                self.subtree_generation(id)
            ),
            LayerKind::AnnotatedRegion { sized, size, .. } => format!(
                "AnnotatedRegion(sized={sized}, size={size:?}, generation={})",
                self.subtree_generation(id)
            ),
            LayerKind::Leader {
                link, size, offset, ..
            } => format!(
                "CompositedTransformTarget(size={size:?}, offset={offset:?}, linked={}, generation={})",
                link.is_linked(),
                self.subtree_generation(id)
            ),
            LayerKind::Follower(FollowerLayer {
                show_when_unlinked,
                offset,
                target_anchor,
                follower_anchor,
                ..
            }) => format!(
                "CompositedTransformFollower(show_when_unlinked={show_when_unlinked}, offset={offset:?}, target_anchor={target_anchor:?}, follower_anchor={follower_anchor:?}, bounds={:?}, generation={})",
                self.subtree_bounds(id, world_transform),
                self.subtree_generation(id)
            ),
        };
        let coverage = match &layer.kind {
            LayerKind::ClipRect { coverage, .. }
            | LayerKind::ClipRRect { coverage, .. }
            | LayerKind::ClipOval { coverage, .. }
            | LayerKind::ClipRSuperellipse { coverage, .. }
            | LayerKind::ClipPath { coverage, .. } => Some(*coverage),
            _ => None,
        };
        if let Some(coverage) = coverage {
            let behavior = incular_core::DiagnosticsProperty::new(
                "clipBehavior",
                Some(coverage.flutter_name().to_owned()),
            );
            let _ = writeln!(out, "{indent}{id:?} parent={parent:?} {kind} {behavior}");
        } else {
            let _ = writeln!(out, "{indent}{id:?} parent={parent:?} {kind}");
        }
        let (next_translation, next_clip) = match &layer.kind {
            LayerKind::Picture { .. } => (world_transform, clip),
            LayerKind::Transform {
                transform: local, ..
            } => (world_transform.then(*local), clip),
            // Children are recorded into the source before the enclosing
            // projective transform and destination clip are applied.
            LayerKind::ProjectiveTransform { .. } => (world_transform, None),
            LayerKind::ClipRect { rect, .. } => {
                let world = world_transform
                    .try_transform_rect_bbox(*rect)
                    .unwrap_or_default();
                (
                    world_transform,
                    Some(clip.map_or(world, |old| old.intersection(world).unwrap_or(world))),
                )
            }
            LayerKind::ClipRRect { .. }
            | LayerKind::ClipOval { .. }
            | LayerKind::ClipRSuperellipse { .. }
            | LayerKind::ClipPath { .. } => {
                // An empty path keeps the incoming clip: this dump never
                // culls, it only narrows what children report.
                let narrowed = clip_world_bounds(&layer.kind, world_transform).map(|world| {
                    clip.map_or(world, |old| old.intersection(world).unwrap_or(world))
                });
                (world_transform, narrowed.or(clip))
            }
            LayerKind::Opacity { .. }
            | LayerKind::ImageOpacity { .. }
            | LayerKind::ProjectiveBandGroup { .. } => (world_transform, clip),
            LayerKind::Blur { .. }
            | LayerKind::Morphology { .. }
            | LayerKind::ViewportStretch { .. }
            | LayerKind::DropShadow { .. } => (world_transform, clip),
            LayerKind::ColorFilter { .. } | LayerKind::Blend { .. } => (world_transform, clip),
            LayerKind::ShaderMask { .. }
            | LayerKind::BackdropFilter { .. }
            | LayerKind::AnnotatedRegion { .. } => (world_transform, clip),
            LayerKind::Leader { offset, .. } => {
                (leader_world_transform(world_transform, *offset), clip)
            }
            LayerKind::Follower(follower) => (
                self.follower_transform(world_transform, follower)
                    .unwrap_or(world_transform),
                clip,
            ),
        };
        let level = self.descend();
        for child in &layer.children {
            self.write_debug_at(
                *child,
                Some(id),
                depth + 1,
                next_translation,
                next_clip,
                out,
            );
        }
        self.ascend(level);
    }
}

fn brush_generation(brush: &Brush) -> u64 {
    match brush {
        Brush::Solid(color) => {
            u64::from(color.red)
                | (u64::from(color.green) << 8)
                | (u64::from(color.blue) << 16)
                | (u64::from(color.alpha) << 24)
        }
        Brush::LinearGradient(gradient) => {
            gradient.stops.id().get()
                ^ u64::from(gradient.start.x.to_bits()).rotate_left(7)
                ^ u64::from(gradient.start.y.to_bits()).rotate_left(13)
                ^ u64::from(gradient.end.x.to_bits()).rotate_left(19)
                ^ u64::from(gradient.end.y.to_bits()).rotate_left(23)
                ^ (gradient.tile_mode as u64).rotate_left(29)
        }
        Brush::RadialGradient(gradient) => {
            gradient.stops.id().get()
                ^ u64::from(gradient.center.x.to_bits()).rotate_left(7)
                ^ u64::from(gradient.center.y.to_bits()).rotate_left(13)
                ^ u64::from(gradient.radius.to_bits()).rotate_left(19)
                ^ (gradient.tile_mode as u64).rotate_left(29)
                ^ gradient.focal.map_or(0, |focal| {
                    u64::from(focal.x.to_bits()).rotate_left(31)
                        ^ u64::from(focal.y.to_bits()).rotate_left(37)
                })
                ^ u64::from(gradient.focal_radius.to_bits()).rotate_left(41)
        }
        Brush::SweepGradient(gradient) => {
            gradient.stops.id().get()
                ^ u64::from(gradient.center.x.to_bits()).rotate_left(7)
                ^ u64::from(gradient.center.y.to_bits()).rotate_left(13)
                ^ u64::from(gradient.start_angle.to_bits()).rotate_left(19)
                ^ (gradient.tile_mode as u64).rotate_left(29)
        }
    }
}

fn leader_world_transform(parent: Transform, offset: Offset) -> Transform {
    if offset == Offset::ZERO {
        parent
    } else {
        parent.then(Transform::translation(offset))
    }
}

fn transform_generation(transform: Transform) -> u64 {
    transform
        .to_kurbo()
        .as_coeffs()
        .iter()
        .enumerate()
        .fold(0, |value, (index, coefficient)| {
            value ^ coefficient.to_bits().rotate_left((index as u32 * 9) % 63)
        })
}

/// A cache-key contribution of a general image filter: every stage's
/// parameters, in application order.
fn image_filter_generation(filter: &ImageFilter) -> u64 {
    filter
        .stages()
        .iter()
        .enumerate()
        .fold(0, |value, (index, stage)| {
            let bits = match stage {
                ImageFilter::Blur(blur) => {
                    u64::from(blur.sigma_x.to_bits()) ^ u64::from(blur.sigma_y.to_bits()) << 32
                }
                ImageFilter::SampledBlur(_) => {
                    use std::hash::{DefaultHasher, Hash, Hasher};
                    let mut hasher = DefaultHasher::new();
                    stage.hash(&mut hasher);
                    hasher.finish()
                }
                ImageFilter::Matrix(matrix) => transform_generation(*matrix),
                ImageFilter::SampledMatrix { transform, quality } => {
                    transform_generation(*transform) ^ (*quality as u64 + 1).rotate_left(11)
                }
                ImageFilter::Dilate { radius_x, radius_y } => {
                    1 ^ u64::from(radius_x.to_bits()) ^ u64::from(radius_y.to_bits()) << 32
                }
                ImageFilter::Erode { radius_x, radius_y } => {
                    2 ^ u64::from(radius_x.to_bits()) ^ u64::from(radius_y.to_bits()) << 32
                }
                ImageFilter::Color(color) => {
                    let ([stage, mode], tint) = color.stage().encoded();
                    color
                        .to_matrix()
                        .iter()
                        .chain(tint.iter())
                        .enumerate()
                        .fold(u64::from(stage) ^ u64::from(mode) << 8, |value, (i, v)| {
                            value ^ u64::from(v.to_bits()).rotate_left(i as u32 * 3 + 1)
                        })
                }
                ImageFilter::Compose { .. } => 0,
            };
            value.rotate_left(17) ^ bits ^ index as u64
        })
}
