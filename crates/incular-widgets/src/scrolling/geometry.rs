use super::*;
use incular_config::{AxisDirection, TextDirection};
use incular_core::compact_sort::CompactSort as _;
use std::{any::Any, cell::OnceCell};

/// Amount of offscreen content a scroll viewport caches on each side.
///
/// Omitting the viewport setting uses its pixel default. An explicitly
/// viewport-relative setting always needs a numeric factor:
///
/// ```compile_fail,E0308
/// use incular_widgets::ScrollCacheExtent;
/// let optional_factor: Option<f32> = None;
/// let cache = ScrollCacheExtent::viewport(optional_factor);
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ScrollCacheExtent {
    Pixels(f32),
    Viewport(f32),
}

impl ScrollCacheExtent {
    #[must_use]
    pub const fn pixels(value: f32) -> Self {
        Self::Pixels(value)
    }

    #[must_use]
    pub const fn viewport(value: f32) -> Self {
        Self::Viewport(value)
    }

    #[must_use]
    pub const fn value(self) -> f32 {
        match self {
            Self::Pixels(value) | Self::Viewport(value) => value,
        }
    }

    /// Resolves an offscreen extent that fits the finite viewport geometry.
    /// Invalid or unrepresentable extents do not request any extra cache.
    #[must_use]
    pub fn resolve(self, viewport_extent: f32) -> f32 {
        let extent = match self {
            Self::Pixels(value) => value,
            Self::Viewport(value) => value * viewport_extent,
        }
        .max(0.);
        let viewport = incular_core::finite_non_negative(viewport_extent);
        if (viewport + 2. * extent).is_finite() {
            extent
        } else {
            0.
        }
    }
}

impl From<f32> for ScrollCacheExtent {
    fn from(value: f32) -> Self {
        Self::pixels(value)
    }
}

/// Stable identity for a child materialized by a sliver.
///
/// The low 32 bits are owned by the leaf sliver. The high 32 bits contain a
/// compact stack of eight-bit group scopes, with the outermost scope in the
/// least-significant byte. Keeping the scope path in the ID means nested main
/// and cross-axis groups cannot accidentally reuse each other's child state.
/// The top 65,536 local values are semantics anchors; the next two
/// values are reserved for resizing-header measurement boxes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct SliverChildId(pub u64);

impl SliverChildId {
    /// Leave reserved identities out of the unknown-count indexed range.
    pub(super) const MAX_LAZY_SLOTS: usize = (u32::MAX - 65_538) as usize;
    pub(super) const HEADER_MINIMUM: Self = Self(Self::MAX_LAZY_SLOTS as u64 + 1);
    pub(super) const HEADER_MAXIMUM: Self = Self(Self::MAX_LAZY_SLOTS as u64 + 2);

    pub(super) const fn list_item(index: usize) -> Self {
        Self(index as u64 + 1)
    }

    pub(crate) fn item_index(self) -> Option<usize> {
        let local = self.0 & u32::MAX as u64;
        if local > Self::MAX_LAZY_SLOTS as u64 {
            return None;
        }
        // The scope bits must not borrow into a zero leaf ID. Box and
        // header slivers use local ID zero, which has no collection index.
        local
            .checked_sub(1)
            .and_then(|index| usize::try_from(index).ok())
    }

    pub(super) fn scoped(sliver: usize, child: Self) -> Self {
        let path = child.0 >> 32;
        let scope = (sliver as u64).saturating_add(1).min(u8::MAX as u64);
        let path = (((path & 0x00ff_ffff) << 8) | scope) & u32::MAX as u64;
        Self((path << 32) | (child.0 & u32::MAX as u64))
    }

    pub(crate) fn scope(self) -> usize {
        let scope = (self.0 >> 32) & u8::MAX as u64;
        scope
            .checked_sub(1)
            .map_or(usize::MAX, |value| value as usize)
    }

    pub(crate) const fn scope_path(self) -> u32 {
        (self.0 >> 32) as u32
    }

    pub(super) fn local(self) -> Self {
        Self((((self.0 >> 32) >> 8) << 32) | (self.0 & u32::MAX as u64))
    }
}

/// Which sliver of a viewport paints on top where slivers overlap (Flutter
/// `SliverPaintOrder`, `rendering/viewport.dart:51`). Hit testing runs in the
/// opposite order, so the sliver on top also receives the pointer first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SliverPaintOrder {
    /// The first sliver paints on top: slivers paint last to first and are
    /// hit-tested first to last. Flutter's default, which keeps a leading
    /// pinned or floating header above the content scrolling under it.
    #[default]
    FirstIsTop,
    /// The last sliver paints on top: slivers paint first to last and are
    /// hit-tested last to first.
    LastIsTop,
}

/// Paint order of a sliver viewport's retained children under
/// [`SliverPaintOrder::FirstIsTop`], as slots into `ids` (the viewport's
/// children, parallel to their sliver ids). Children of one top-level sliver
/// keep their own order; whole slivers paint last to first (Flutter
/// `RenderViewport.childrenInPaintOrder`). `None` means the children already
/// paint in that order. [`SliverPaintOrder::LastIsTop`] always paints in
/// child order. The viewport's element keeps the result with its ids, since
/// every pointer event reads it.
pub(crate) fn sliver_paint_slots(ids: &[SliverChildId]) -> Option<Box<[usize]>> {
    let first = ids.first()?.scope();
    if ids.iter().all(|id| id.scope() == first) {
        return None;
    }
    let mut slots: Vec<usize> = (0..ids.len()).collect();
    slots.compact_sort_by_key(|slot| std::cmp::Reverse(ids[*slot].scope()));
    Some(slots.into_boxed_slice())
}

/// One child placement returned by a render sliver.
#[derive(Clone, Debug)]
pub struct SliverChildLayout {
    pub id: SliverChildId,
    pub widget: Widget,
    /// Logical accessibility position. This is independent from `id` because
    /// rows, reorderable keys, and animated entries may use a different
    /// retained identity than their collection position.
    pub semantic_index: Option<usize>,
    /// Main-axis content offset before the viewport scroll transform.
    /// Keep precision through translation back into the visible window.
    pub offset: f64,
    /// Cross-axis content offset.
    pub cross_offset: f32,
    /// Box constraints used when the retained child is laid out.
    pub constraints: Constraints,
    /// Measured/estimated main-axis extent used for anchor and pinning math.
    pub extent: f32,
    /// Placement and stacking policy within the viewport.
    pub placement: SliverChildPlacement,
}

/// The layout position and keep-alive parent data of a sliver box child.
/// Unattached children do not yet have an index or a layout offset.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SliverMultiBoxAdaptorParentData {
    pub index: Option<isize>,
    pub layout_offset: Option<f32>,
    pub keep_alive: bool,
}

impl std::fmt::Display for SliverMultiBoxAdaptorParentData {
    fn fmt(&self, output: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.index {
            Some(index) => write!(output, "index={index}; ")?,
            None => write!(output, "index=null; ")?,
        }
        if self.keep_alive {
            write!(output, "keepAlive; ")?;
        }
        match self.layout_offset {
            Some(offset) => write!(output, "layoutOffset={offset:?}"),
            None => write!(output, "layoutOffset=None"),
        }
    }
}

impl SliverChildLayout {
    /// Layout parent data before viewport paint transforms. The physical
    /// child index includes separators; it is not its accessibility index.
    #[must_use]
    pub fn parent_data(&self) -> SliverMultiBoxAdaptorParentData {
        SliverMultiBoxAdaptorParentData {
            index: self
                .id
                .item_index()
                .and_then(|index| isize::try_from(index).ok()),
            layout_offset: Some(self.offset as f32),
            keep_alive: self.widget.keep_alive_request(),
        }
    }
}

/// Retained placement of a sliver child relative to ordinary content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SliverChildPlacement {
    /// Translate with the content and use normal paint order.
    Flow,
    /// Laid out in the sliver cache but outside its current paint window.
    /// Remains available to accessibility traversal, but does not paint or hit-test.
    CacheOnly,
    /// Keep the element alive outside the sliver cache without displaying it.
    Parked,
    /// Lay out a prototype to obtain its size, without painting or input.
    MeasureOnly,
    /// Read the child's dry size before its normal layout, without painting
    /// or invoking retained layout side effects.
    #[doc(hidden)]
    DryMeasureOnly,
    /// Pin to the viewport edge and paint above flowing content.
    Pinned,
    /// Use sliver-computed placement and paint above flowing content.
    Floating,
}

impl SliverChildPlacement {
    pub(crate) const fn is_hidden(self) -> bool {
        matches!(self, Self::Parked) || self.is_measurement()
    }

    pub(crate) const fn is_measurement(self) -> bool {
        matches!(self, Self::MeasureOnly | Self::DryMeasureOnly)
    }
}

/// Result of laying out one render sliver.
#[derive(Clone, Debug)]
pub struct SliverLayout {
    pub geometry: SliverGeometry,
    pub children: Vec<SliverChildLayout>,
    /// Overlap absorbed for a following nested viewport.
    pub absorbed_overlap: f32,
}

impl SliverLayout {
    pub(super) fn empty(geometry: SliverGeometry) -> Self {
        Self {
            geometry,
            children: Vec::new(),
            absorbed_overlap: 0.,
        }
    }
}

/// Main-axis insets resolved by a padding sliver's most recent layout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SliverPaddingExtents {
    pub before: f32,
    pub after: f32,
}

/// Grid-specific reconciliation data, scoped like its real sliver children.
#[doc(hidden)]
pub struct PackedGridReport {
    pub(crate) path: SliverChildId,
    pub(crate) identity: u64,
    pub(crate) columns: usize,
    pub(crate) rebuilds: Vec<(usize, Widget)>,
    pub(crate) moves: Vec<(usize, usize)>,
}

/// Retained sliver protocol. Implementations receive viewport constraints and
/// return geometry plus only the children needed for the current paint/cache
/// interval. This is the analogue of Flutter's `RenderSliver` contract.
pub trait RenderSliver {
    fn perform_layout(&mut self, constraints: SliverConstraints) -> SliverLayout;

    /// Regular grid paths, identities and packing widths. Paths use the
    /// same nesting as child IDs, without the leaf row number. A packing
    /// width of zero denotes independently owned tiles.
    #[doc(hidden)]
    fn packed_grids(&self, _out: &mut Vec<super::PackedGridReport>) {}

    /// The scroll extents of a sliver's items by index, for slivers that an
    /// [`ItemScrollController`](incular_scroll::ItemScrollController) can
    /// address.
    #[doc(hidden)]
    fn item_extents(&mut self) -> Option<&mut dyn super::SliverItemExtents> {
        None
    }

    /// Visits the slivers below this one that an `ItemScrollController`
    /// drives. Wrappers and groups forward it.
    #[doc(hidden)]
    fn visit_item_slivers(
        &self,
        _place: super::ItemSliverPlace,
        _visit: &mut dyn FnMut(&Rc<super::ItemSliver>, super::ItemSliverPlace),
    ) {
    }

    /// Whether mounted children are inserted backwards before a retained
    /// leading child, independently of the final layout order.
    #[doc(hidden)]
    fn mounts_prepended_children_in_reverse(&self) -> bool {
        false
    }

    /// Whether the latest layout has yet to discover the trailing extent.
    #[doc(hidden)]
    fn has_open_trailing_extent(&self) -> bool {
        false
    }

    /// Dimensions observed by the most recent layout, where the sliver
    /// exposes them. A newly constructed sliver has no dimensions yet.
    fn layout_dimensions(&self) -> Option<incular_scroll::SliverLayoutDimensions> {
        None
    }

    /// Settings retained by a persistent header, if this sliver is one.
    fn persistent_header_settings(&self) -> Option<super::PersistentHeaderLayoutSettings> {
        None
    }

    /// Lets a variable sliver use a measured leading estimate when its
    /// reported extent also determines where later group members start.
    #[doc(hidden)]
    fn use_group_placement_estimate(&mut self) {}

    /// Whether a leading layout can improve the estimated scroll extent.
    #[doc(hidden)]
    fn can_sample_startup_extents(&self) -> bool {
        false
    }

    /// Lets natural rows seed unknown positions for a startup seek.
    #[doc(hidden)]
    fn seed_uniform_scroll_positions(&mut self) {}

    /// Resolved insets for a padding sliver, in its direction of growth.
    /// Before layout and for slivers without their own padding this is absent.
    fn padding_extents(&self) -> Option<SliverPaddingExtents> {
        None
    }

    /// Local outside and child rectangles from the most recent layout.
    #[cfg(debug_assertions)]
    #[doc(hidden)]
    fn debug_padding_region(&self) -> Option<(Rect, Option<Rect>)> {
        None
    }

    /// Flutter RenderSliverPadding.beforePadding, when applicable.
    fn before_padding(&self) -> Option<f32> {
        self.padding_extents().map(|padding| padding.before)
    }

    /// Flutter RenderSliverPadding.afterPadding, when applicable.
    fn after_padding(&self) -> Option<f32> {
        self.padding_extents().map(|padding| padding.after)
    }

    /// Appends padding ancestors of a child hit in leaf-to-root order.
    /// Layout-only wrappers may forward the same viewport-scoped hit.
    #[doc(hidden)]
    fn append_padding_hit_path(
        &self,
        _child: SliverChildId,
        _path: &mut Vec<SliverPaddingExtents>,
    ) {
    }

    /// An explicit cross-axis extent reported by the most recent layout.
    /// When absent, consumers keep the incoming cross-axis extent.
    fn reported_cross_axis_extent(&self) -> Option<f32> {
        None
    }

    /// Annotation metadata from the most recent layout. Unannotated
    /// slivers and slivers that have never laid out return None.
    fn semantic_annotation_metadata(
        &self,
    ) -> Option<incular_semantics::SemanticAnnotationMetadata> {
        None
    }

    /// Lets a sliver adjust a reveal request in its mounted child's
    /// coordinate space and schedule any required presentation change.
    /// The default leaves the target rectangle unchanged.
    #[doc(hidden)]
    fn reveal_child(
        &mut self,
        _child: SliverChildId,
        _rect: Rect,
        _options: &ShowOnScreen,
    ) -> Option<Rect> {
        None
    }

    /// Identifies when scrolling invalidates retained child geometry.
    /// Override for headers or custom slivers whose placement changes inside
    /// an already materialized cache window.
    fn scroll_layout_dependency(&self) -> SliverScrollDependency {
        SliverScrollDependency::CacheWindow
    }

    /// Returns the logical child count when this sliver is backed by an
    /// indexed child delegate. Non-indexed slivers leave it unknown.
    fn child_count(&self) -> Option<usize> {
        None
    }

    /// The end-padding option on a fill-viewport sliver, if applicable.
    #[doc(hidden)]
    fn viewport_pads_ends(&self) -> Option<bool> {
        None
    }

    /// Records the exact extent measured by the retained child tree.
    fn set_child_extent(&mut self, _child: SliverChildId, _extent: f32) -> bool {
        false
    }

    /// Structural/measurement revision used to invalidate a viewport's
    /// materialized child range without rebuilding the application.
    fn revision(&self) -> u64 {
        0
    }

    /// Advances retained sliver-local animation state without rebuilding the
    /// application widget description. The viewport calls this from the
    /// compositor phase, and schedules layout only when geometry changed.
    fn tick(&mut self, _now: Instant) -> bool {
        false
    }

    /// Whether another frame is required for sliver-local animation.
    fn is_animating(&self) -> bool {
        false
    }

    /// Receives whether the environment disables animations. The owning viewport
    /// pushes it before ticking; wrappers forward it to their inner sliver. The
    /// default ignores it so slivers without motion policy keep existing
    /// behavior exactly.
    fn set_reduced_motion(&mut self, _reduced: bool) {}

    /// Downcast hook for compatible-state transfer across descriptor updates.
    /// Only slivers with retained measurement override this; the default
    /// keeps every other sliver replaceable without coupling them together.
    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        None
    }

    /// Invalidates retained measurement for one materialized child after its
    /// subtree rebuilt with new content. Routing mirrors
    /// [`RenderSliver::set_child_extent`]: sequences descend by scope and
    /// transparent wrappers forward; measured slivers demote back to an
    /// unverified estimate for unbounded revalidation. The default is a
    /// no-op so stateless slivers ignore content rebuilds.
    fn invalidate_child_measurement(&mut self, _child: SliverChildId) {}

    /// Updates parent data on a live child without rerunning the delegate.
    /// Grid lanes pass the tile's own index inside the materialized row.
    #[doc(hidden)]
    fn set_child_keep_alive(
        &mut self,
        _child: SliverChildId,
        _grid_tile: Option<usize>,
        _keep_alive: bool,
    ) -> bool {
        false
    }

    /// Retains an active editor independently of explicit KeepAlive.
    #[doc(hidden)]
    fn set_child_focus_keep_alive(
        &mut self,
        _child: SliverChildId,
        _grid_tile: Option<usize>,
        _keep_alive: bool,
    ) -> bool {
        false
    }

    /// Routes one source without clearing another source's retention.
    #[doc(hidden)]
    fn update_child_retention(
        &mut self,
        child: SliverChildId,
        grid_tile: Option<usize>,
        source: SliverKeepAliveSource,
        keep_alive: bool,
    ) -> bool {
        match source {
            SliverKeepAliveSource::Explicit => {
                self.set_child_keep_alive(child, grid_tile, keep_alive)
            }
            SliverKeepAliveSource::Focus => {
                self.set_child_focus_keep_alive(child, grid_tile, keep_alive)
            }
            SliverKeepAliveSource::Automatic => false,
        }
    }
}

/// Independent owners of retained sliver parent data.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SliverKeepAliveSource {
    Explicit,
    Focus,
    Automatic,
}

/// Scroll input that invalidates a sliver's retained layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SliverScrollDependency {
    /// Existing children can be translated until the cache window is exhausted.
    CacheWindow,
    /// Every scroll offset change can alter child size or placement.
    ScrollOffset,
}

/// Obstruction in the laid-out growth run before a viewport child.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct SliverRevealGeometry {
    pub(crate) pins_at_edge: bool,
    pub(crate) obstruction_before: f32,
    pub(crate) reverse_growth: bool,
    /// Leading-edge adjustment to this sliver's approximate paint clip.
    /// Independent of the cache bounds used to retain offscreen semantics.
    pub(crate) semantic_clip_inset: f32,
    pub(crate) outside_paint_and_cache: bool,
    #[cfg(debug_assertions)]
    pub(crate) debug_region: Option<DebugSliverRegion>,
}

/// Where a visible sliver paints in its viewport, for the debug overlays.
#[cfg(debug_assertions)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct DebugSliverRegion {
    pub(crate) bounds: Rect,
    pub(crate) axis: incular_config::Axis,
    pub(crate) reversed: bool,
    /// Set for a sliver with padding of its own: the area of its child.
    pub(crate) padding: Option<Option<Rect>>,
}

impl SliverRevealGeometry {
    /// Reserves the covered strip in logical scroll-direction coordinates.
    pub(crate) fn reserve(self, leading: f32, trailing: f32) -> (f32, f32) {
        let obstruction = self.obstruction_before.min((trailing - leading).max(0.));
        if self.reverse_growth {
            (leading, trailing - obstruction)
        } else {
            (leading + obstruction, trailing)
        }
    }
}

/// Apply the same parent scope as the group's real child layout.
pub(super) fn append_scoped_packed_grids(
    sliver: &dyn RenderSliver,
    scope: usize,
    out: &mut Vec<super::PackedGridReport>,
) {
    let start = out.len();
    sliver.packed_grids(out);
    for grid in &mut out[start..] {
        grid.path = SliverChildId::scoped(scope, grid.path);
    }
}

/// Private bridge for widget materialization and viewport-scoped child IDs.
pub(crate) trait SliverViewportDelegate {
    /// Regular grid paths, identities and packing widths in scope-path order.
    fn packed_grids(&self, _out: &mut Vec<super::PackedGridReport>) {}

    /// Visits the slivers an `ItemScrollController` drives, with what the
    /// viewport of extent `viewport` adds to their place.
    fn visit_item_slivers(
        &self,
        _viewport: f32,
        _visit: &mut dyn FnMut(&Rc<super::ItemSliver>, super::ItemSliverPlace),
    ) {
    }

    fn single_sliver_mounts_prepended_children_in_reverse(&self) -> bool {
        false
    }

    /// The active center slot and anchor for retained diagnostics.
    fn diagnostic_center(&self) -> (Option<usize>, f32) {
        (None, 0.)
    }

    fn has_open_leading_extent(&self) -> bool {
        false
    }

    fn has_open_trailing_extent(&self) -> bool {
        false
    }

    fn sliver_layout_dimensions(
        &self,
        _index: usize,
    ) -> Option<incular_scroll::SliverLayoutDimensions> {
        None
    }
    fn persistent_header_settings(
        &self,
        _index: usize,
    ) -> Option<super::PersistentHeaderLayoutSettings> {
        None
    }
    fn can_sample_startup_extents(&self) -> bool {
        false
    }
    fn seed_uniform_scroll_positions(&self) {}
    fn scroll_layout_dependency(&self) -> SliverScrollDependency;
    fn perform_layout(&self, constraints: SliverConstraints) -> SliverViewportLayout;
    fn set_child_extent(&self, child: SliverChildId, extent: f32) -> bool;
    fn reveal_geometry(&self, _child: SliverChildId) -> SliverRevealGeometry {
        SliverRevealGeometry::default()
    }
    fn reveal_child(
        &self,
        child: SliverChildId,
        rect: Rect,
        options: &ShowOnScreen,
    ) -> Option<Rect>;
    fn revision(&self) -> u64;
    #[cfg(debug_assertions)]
    fn has_debug_padding_sources(&self) -> bool {
        let mut found = false;
        self.visit_debug_slivers(&mut |sliver| found |= sliver.padding.is_some());
        found
    }
    #[cfg(debug_assertions)]
    fn visit_debug_slivers(&self, _visit: &mut dyn FnMut(DebugSliverRegion)) {}

    fn sliver_count(&self) -> usize;
    fn sliver_pads_ends(&self, _index: usize) -> Option<bool> {
        None
    }
    fn sliver_padding_extents(&self, _index: usize) -> Option<SliverPaddingExtents> {
        None
    }
    fn append_padding_hit_path(
        &self,
        _child: SliverChildId,
        _path: &mut Vec<SliverPaddingExtents>,
    ) {
    }

    fn child_count(&self) -> Option<usize>;
    fn tick(&self, now: Instant) -> bool;
    fn is_animating(&self) -> bool;
    /// Downcast hook for compatible-state transfer. Only sequence delegates
    /// override this; every other delegate keeps the replaceable default.
    fn as_any(&self) -> Option<&dyn Any> {
        None
    }
    /// Inherits compatible retained sliver state (validated measurements,
    /// reversal tracking) from the delegate this one replaces. The default is
    /// a no-op so custom delegates keep existing replacement semantics.
    /// `probes` counts rows examined while adopting, so callers can
    /// prove the work stays proportional to measured rows.
    fn adopt_compatible_state(
        &self,
        _previous: &dyn SliverViewportDelegate,
        _probes: &mut u64,
        _preserve_anchor: bool,
    ) {
    }
    /// Invalidates one viewport-scoped child's retained measurement after a
    /// content rebuild below it. Returns whether a sliver was found to
    /// notify; the default reports none.
    fn invalidate_sliver_child(&self, _child: SliverChildId) -> bool {
        false
    }
    fn update_child_retention(
        &self,
        _child: SliverChildId,
        _grid_tile: Option<usize>,
        _source: SliverKeepAliveSource,
        _keep_alive: bool,
    ) -> bool {
        false
    }

    /// Pushes whether the environment disables animations toward snap-capable
    /// descendants. The default ignores it; sequence delegates override it to
    /// reach headers nested behind transparent wrappers.
    fn set_reduced_motion(&self, _reduced: bool) {}
}

type SliverDelegateFactory = Box<dyn FnOnce() -> Rc<dyn SliverViewportDelegate>>;

/// Builds the opposite horizontal sliver sequence only if directionality needs it.
/// Custom slivers receive the same physical axis at construction and at layout.
pub(crate) struct AlternateSliverDelegate {
    value: OnceCell<Rc<dyn SliverViewportDelegate>>,
    factory: RefCell<Option<SliverDelegateFactory>>,
}

impl AlternateSliverDelegate {
    pub(super) fn new(factory: impl FnOnce() -> Rc<dyn SliverViewportDelegate> + 'static) -> Self {
        Self {
            value: OnceCell::new(),
            factory: RefCell::new(Some(Box::new(factory))),
        }
    }

    pub(crate) fn get(&self) -> Rc<dyn SliverViewportDelegate> {
        self.value
            .get_or_init(|| {
                let factory = self
                    .factory
                    .borrow_mut()
                    .take()
                    .expect("sliver delegate factory");
                factory()
            })
            .clone()
    }
}

type PrimaryDelegateBuild = dyn Fn(&ScrollController, bool) -> Rc<dyn SliverViewportDelegate>;
type PrimaryDelegateCache = (ScrollController, bool, Rc<dyn SliverViewportDelegate>);

/// Custom slivers can subscribe to their controller at construction. Keep the
/// delegate for the selected primary controller and effective axis direction.
pub(crate) struct ControllerSliverDelegate {
    build: Box<PrimaryDelegateBuild>,
    cached: RefCell<Option<PrimaryDelegateCache>>,
}

impl ControllerSliverDelegate {
    pub(super) fn new(
        build: impl Fn(&ScrollController, bool) -> Rc<dyn SliverViewportDelegate> + 'static,
    ) -> Self {
        Self {
            build: Box::new(build),
            cached: RefCell::new(None),
        }
    }

    pub(crate) fn get(
        &self,
        controller: &ScrollController,
        reverse: bool,
    ) -> Rc<dyn SliverViewportDelegate> {
        if let Some((_, _, delegate)) = self
            .cached
            .borrow()
            .as_ref()
            .filter(|(c, r, _)| c == controller && *r == reverse)
        {
            return delegate.clone();
        }
        let delegate = (self.build)(controller, reverse);
        *self.cached.borrow_mut() = Some((controller.clone(), reverse, delegate.clone()));
        delegate
    }
}

#[derive(Clone, Default)]
pub(crate) enum SliverAxisResolution {
    #[default]
    Physical,
    Inherited,
    /// Custom slivers can use the resolved direction at creation time.
    InheritedWithDelegate(Rc<AlternateSliverDelegate>),
}

#[derive(Clone)]
pub struct SliverViewportConfig {
    pub(crate) controller: ScrollController,
    /// Origin of the current laid-out rows; translating within the retained
    /// cache uses the same origin without touching child layout.
    pub(crate) retained_scroll_origin: std::cell::Cell<f32>,
    pub(crate) primary_selection: PrimaryScrollSelection,
    pub(crate) uses_primary_scope: bool,
    pub(crate) primary_delegate: Option<Rc<ControllerSliverDelegate>>,
    /// The mounted scroll view owns its position (independent of the
    /// controller handle). A raw viewport may instead replace its offset.
    pub(crate) preserve_scroll_position_on_rebuild: bool,
    pub(crate) start_fresh_scroll_position: bool,
    pub(crate) restoration_id: Option<incular_core::RestorationKey>,
    pub(crate) restoration_bucket: Option<incular_core::RestorationScope>,
    pub(crate) axis: Axis,
    pub(crate) reverse: bool,
    pub(crate) cross_axis_direction: Option<AxisDirection>,
    pub(crate) text_direction: Option<TextDirection>,
    pub(crate) safe_insets: EdgeInsets,
    pub(crate) media_axis_padding: MediaAxisPadding,
    /// Raw viewports supply a physical axis; high-level scroll views
    /// resolve a horizontal axis against Directionality.
    pub(crate) axis_resolution: SliverAxisResolution,
    pub(crate) physics: ScrollPhysics,
    pub(crate) increment_calculator: Option<crate::ScrollIncrementCalculator>,
    pub(crate) cache_extent: ScrollCacheExtent,
    /// Pages leave the retained tree when their whole extent leaves the cache.
    pub(crate) evict_outside_cache: bool,
    pub(crate) shrink_wrap: bool,
    pub(crate) clip_behavior: Clip,
    pub(crate) drag_start_behavior: DragStartBehavior,
    pub(crate) hit_test_behavior: crate::gestures::HitTestBehavior,
    /// Flutter `Viewport.paintOrder`; [`SliverPaintOrder::FirstIsTop`] by default.
    pub(crate) paint_order: SliverPaintOrder,
    pub(crate) delegate: Rc<dyn SliverViewportDelegate>,
    pub(crate) child_layout_observer: Option<Rc<dyn super::SliverChildDelegate>>,
    pub(crate) semantic_child_count: Option<usize>,
    /// Every other physical slot is a separator, not an indexed list item.
    pub(crate) semantic_indices_skip_separators: bool,
    /// `Some(page)` when the view set no physics: lowering takes the ambient
    /// `ScrollBehavior`'s, with page snapping on top for `page`.
    pub(crate) inherit_physics: Option<bool>,
    pub(crate) default_always_scrollable: bool,
    pub(crate) keyboard_dismissal: SliverKeyboardDismissal,
    /// The ambient scroll behavior, resolved at lowering.
    pub(crate) behavior: crate::scroll_behavior::ResolvedScrollBehavior,
}

/// ListView without explicit padding consumes the nearest MediaQuery's
/// main-axis padding and leaves the rest visible to its logical children.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum MediaAxisPadding {
    #[default]
    Disabled,
    Missing,
    Scoped,
}

impl MediaAxisPadding {
    pub(crate) fn edges(axis: Axis) -> incular_config::MediaQueryEdges {
        incular_config::MediaQueryEdges {
            left: axis == Axis::Horizontal,
            top: axis == Axis::Vertical,
            right: axis == Axis::Horizontal,
            bottom: axis == Axis::Vertical,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum PrimaryScrollSelection {
    #[default]
    Local,
    Automatic,
    Forced,
}

impl PrimaryScrollSelection {
    pub(crate) fn for_view(has_controller: bool, primary: Option<bool>) -> Self {
        if has_controller || primary == Some(false) {
            Self::Local
        } else if primary == Some(true) {
            Self::Forced
        } else {
            Self::Automatic
        }
    }

    pub(crate) fn resolve(
        self,
        scope: crate::environment::PrimaryScrollScope,
        platform: incular_config::TargetPlatform,
        axis: Axis,
    ) -> Option<ScrollController> {
        match self {
            Self::Forced => scope.position_controller().cloned(),
            Self::Automatic if scope.accepts(platform, axis) => {
                scope.position_controller().cloned()
            }
            _ => None,
        }
    }
}

/// A raw Viewport paints slivers but does not install the ScrollView's
/// keyboard dismissal listener.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum SliverKeyboardDismissal {
    #[default]
    Disabled,
    Inherited,
    Explicit(crate::ScrollViewKeyboardDismissBehavior),
}

impl SliverViewportConfig {
    pub(crate) const fn effective_axis_direction(&self) -> AxisDirection {
        match (self.axis, self.reverse) {
            (Axis::Vertical, false) => AxisDirection::Down,
            (Axis::Vertical, true) => AxisDirection::Up,
            (Axis::Horizontal, false) => AxisDirection::Right,
            (Axis::Horizontal, true) => AxisDirection::Left,
        }
    }

    pub(crate) fn effective_cross_axis_direction(&self) -> AxisDirection {
        self.cross_axis_direction.unwrap_or_else(|| {
            if self.axis.is_vertical() {
                if self.text_direction == Some(TextDirection::Rtl) {
                    AxisDirection::Left
                } else {
                    AxisDirection::Right
                }
            } else {
                AxisDirection::Down
            }
        })
    }

    /// The viewport's configured prefetch extent (not the resolved length).
    #[must_use]
    pub const fn scroll_cache_extent(&self) -> ScrollCacheExtent {
        self.cache_extent
    }

    /// Numeric compatibility view of the extent, in the configured units.
    #[must_use]
    pub const fn cache_extent(&self) -> f32 {
        self.cache_extent.value()
    }

    /// Whether the numeric compatibility value denotes pixels or viewports.
    #[must_use]
    pub const fn cache_extent_style(&self) -> crate::CacheExtentStyle {
        match self.cache_extent {
            ScrollCacheExtent::Pixels(_) => crate::CacheExtentStyle::Pixels,
            ScrollCacheExtent::Viewport(_) => crate::CacheExtentStyle::Viewport,
        }
    }

    /// The retained viewport's configured clip, even if its content fits.
    #[must_use]
    pub const fn clip_behavior(&self) -> Clip {
        self.clip_behavior
    }

    /// Reads the retained fill-viewport end-padding option without requiring
    /// any pages to have been materialized.
    #[doc(hidden)]
    #[must_use]
    pub fn sliver_pads_ends(&self, index: usize) -> Option<bool> {
        self.delegate.sliver_pads_ends(index)
    }

    /// The sliver's overlap-adjusted clip, if it differs from the viewport bounds.
    pub(crate) fn overlap_paint_clip(
        &self,
        incoming: Constraints,
        viewport: Size,
        geometry: SliverRevealGeometry,
    ) -> Option<Rect> {
        let inset = geometry.semantic_clip_inset;
        // Although shrink-wrap measures its retained children with a finite
        // working size, Flutter has no finite start of overlap when the
        // incoming maximum along the scroll axis is infinite.
        let bounded = match self.axis {
            Axis::Horizontal => incoming.is_width_bounded(),
            Axis::Vertical => incoming.is_height_bounded(),
        };
        if inset == 0. || (self.shrink_wrap && !bounded) {
            return None;
        }
        let origin = self.axis.offset(
            if self.reverse ^ geometry.reverse_growth {
                0.
            } else {
                inset
            },
            0.,
        );
        let main = (self.axis.main_extent(viewport) - inset).max(0.);
        Some(Rect::from_origin_size(
            origin,
            self.axis.size(main, self.axis.cross_extent(viewport)),
        ))
    }
}

impl std::fmt::Debug for SliverViewportConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SliverViewportConfig")
            .field("axis", &self.axis)
            .field("reverse", &self.reverse)
            .field("cross_axis_direction", &self.cross_axis_direction)
            .field("physics", &self.physics)
            .field("cache_extent", &self.cache_extent)
            .field("shrink_wrap", &self.shrink_wrap)
            .field("clip_behavior", &self.clip_behavior)
            .field("drag_start_behavior", &self.drag_start_behavior)
            .field("hit_test_behavior", &self.hit_test_behavior)
            .field("paint_order", &self.paint_order)
            .field("sliver_count", &self.delegate.sliver_count())
            .finish()
    }
}

impl PartialEq for SliverViewportConfig {
    fn eq(&self, other: &Self) -> bool {
        self.controller == other.controller
            && self.primary_selection == other.primary_selection
            && self.uses_primary_scope == other.uses_primary_scope
            && self.preserve_scroll_position_on_rebuild == other.preserve_scroll_position_on_rebuild
            && self.start_fresh_scroll_position == other.start_fresh_scroll_position
            && self.restoration_id == other.restoration_id
            && match (&self.restoration_bucket, &other.restoration_bucket) {
                (Some(a), Some(b)) => a.same_location(b),
                (None, None) => true,
                _ => false,
            }
            && self.axis == other.axis
            && self.reverse == other.reverse
            && self.cross_axis_direction == other.cross_axis_direction
            && self.text_direction == other.text_direction
            && self.safe_insets == other.safe_insets
            && self.media_axis_padding == other.media_axis_padding
            && self.physics == other.physics
            && self.increment_calculator == other.increment_calculator
            && self.cache_extent == other.cache_extent
            && self.evict_outside_cache == other.evict_outside_cache
            && self.shrink_wrap == other.shrink_wrap
            && self.clip_behavior == other.clip_behavior
            && self.drag_start_behavior == other.drag_start_behavior
            && self.hit_test_behavior == other.hit_test_behavior
            && self.paint_order == other.paint_order
            && self.semantic_child_count == other.semantic_child_count
            && self.semantic_indices_skip_separators == other.semantic_indices_skip_separators
            && self.inherit_physics == other.inherit_physics
            && self.default_always_scrollable == other.default_always_scrollable
            && self.keyboard_dismissal == other.keyboard_dismissal
            && self.behavior == other.behavior
            && match (&self.child_layout_observer, &other.child_layout_observer) {
                (Some(a), Some(b)) => Rc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            }
            && Rc::ptr_eq(&self.delegate, &other.delegate)
    }
}

#[derive(Clone, Debug)]
pub(crate) struct SliverViewportLayout {
    pub geometry: SliverGeometry,
    pub children: Vec<SliverChildLayout>,
    /// Scroll extent before offset zero: the position can scroll back to
    /// `-leading_extent` (Flutter `minScrollExtent`). Zero unless slivers
    /// before a center reach above the anchor.
    pub leading_extent: f32,
    /// The slivers before this index grow in reverse from the center
    /// (Flutter `GrowthDirection.reverse`).
    pub reverse_slivers: usize,
}

impl SliverViewportLayout {
    /// Whether `child` belongs to a sliver that grows in reverse. Such a
    /// child is placed by its trailing edge, the edge nearer the center, so
    /// a measured extent that differs from its estimate moves its leading
    /// edge instead.
    pub(crate) fn grows_in_reverse(&self, child: &SliverChildLayout) -> bool {
        child.id.scope() < self.reverse_slivers
    }
}
