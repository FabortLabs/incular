use super::layout::{SliverSafePadding, fill_viewport_extent};
use super::masonry::{Masonry, MasonryRenderSliver};
use super::*;
use incular_config::AxisDirection;
use incular_core::finite_non_negative;
use incular_scroll::FixedExtentSliverMetrics;

/// Unified sliver protocol. A sliver creates a retained render-sliver node.
///
/// Box children and slivers have different layout contracts. Insert a box
/// in a viewport using [`SliverToBoxAdapter`]. To host a sliver in a box,
/// first give the sliver its own [`Viewport`].
///
/// ```
/// use incular_widgets::{DecoratedBox, Row, SizedBox, Sliver, SliverPadding,
///     SliverToBoxAdapter, Viewport, Widget};
/// use incular_config::EdgeInsets;
/// let sliver = SliverPadding::new(EdgeInsets::ZERO, SliverToBoxAdapter::new(SizedBox::new()));
/// let view = Viewport::new([Box::new(sliver) as Box<dyn Sliver>]);
/// let _ = Row::new([Widget::from(DecoratedBox::new(view))]);
/// ```
///
/// A raw sliver is not a decoration's box child:
///
/// ```compile_fail,E0277
/// use incular_widgets::{DecoratedBox, SliverList, Widget};
/// let _ = DecoratedBox::new(SliverList::list(Vec::<Widget>::new()));
/// ```
///
/// Nor can a row lay out a raw sliver:
///
/// ```compile_fail,E0277
/// use incular_widgets::{Row, SliverList, Widget};
/// let _ = Row::new([SliverList::list(Vec::<Widget>::new())]);
/// ```
///
/// A raw box cannot be a viewport child:
///
/// ```compile_fail,E0277
/// use incular_widgets::{SizedBox, Sliver, Viewport};
/// let _ = Viewport::new([Box::new(SizedBox::new()) as Box<dyn Sliver>]);
/// ```
///
/// Sliver padding does not turn a box into a sliver:
///
/// ```compile_fail,E0277
/// use incular_widgets::{SizedBox, SliverPadding};
/// use incular_config::EdgeInsets;
/// let _ = SliverPadding::new(EdgeInsets::ZERO, SizedBox::new());
/// ```
pub trait Sliver {
    fn build(&self, controller: &ScrollController) -> Widget;

    /// Identity of this direct sliver, independently of its box descendants.
    fn sliver_key(&self) -> Option<&WidgetKey> {
        None
    }

    /// Gives this sliver an identity that a viewport can use as its center.
    #[must_use]
    fn with_key(self, key: impl Into<WidgetKey>) -> KeyedSliver<Self>
    where
        Self: Sized,
    {
        KeyedSliver {
            key: key.into(),
            sliver: self,
        }
    }

    /// Cross-axis groups use this flex when the sliver is wrapped in
    /// [`SliverCrossAxisExpanded`]. Ordinary slivers occupy one equal lane.
    fn cross_axis_flex(&self) -> Option<usize> {
        None
    }

    /// Builds a sliver with the owning viewport's axis and direction.  The
    /// default keeps existing custom slivers source-compatible; built-in
    /// headers override it so pinning also works in horizontal/reversed
    /// viewports.
    fn build_with_config(
        &self,
        controller: &ScrollController,
        _axis: Axis,
        _reverse: bool,
    ) -> Widget {
        self.build(controller)
    }

    /// Lowers a direct lane under a cross-axis group. Transparent
    /// descriptors forward this entry point; render owners use the normal
    /// factory for their own children.
    #[doc(hidden)]
    fn create_cross_axis_group_child(
        &self,
        controller: &ScrollController,
        axis: Axis,
        reverse: bool,
    ) -> Box<dyn RenderSliver> {
        self.create_render_sliver(controller, axis, reverse)
    }

    /// Creates the retained sliver protocol implementation. The default is a
    /// true `SliverToBoxAdapter`, which preserves source compatibility for
    /// custom slivers while built-ins override it with lazy geometry-aware
    /// implementations.
    fn create_render_sliver(
        &self,
        controller: &ScrollController,
        axis: Axis,
        reverse: bool,
    ) -> Box<dyn RenderSliver> {
        Box::new(BoxRenderSliver::new(
            self.build_with_config(controller, axis, reverse),
        ))
    }
}

/// A key attached to an entire sliver, not to one of its box children.
#[derive(Clone)]
pub struct KeyedSliver<S> {
    key: WidgetKey,
    sliver: S,
}

impl<S: Sliver> Sliver for KeyedSliver<S> {
    fn build(&self, controller: &ScrollController) -> Widget {
        self.sliver.build(controller)
    }

    fn sliver_key(&self) -> Option<&WidgetKey> {
        Some(&self.key)
    }

    fn cross_axis_flex(&self) -> Option<usize> {
        self.sliver.cross_axis_flex()
    }

    fn build_with_config(
        &self,
        controller: &ScrollController,
        axis: Axis,
        reverse: bool,
    ) -> Widget {
        self.sliver.build_with_config(controller, axis, reverse)
    }

    fn create_cross_axis_group_child(
        &self,
        controller: &ScrollController,
        axis: Axis,
        reverse: bool,
    ) -> Box<dyn RenderSliver> {
        self.sliver
            .create_cross_axis_group_child(controller, axis, reverse)
    }

    fn create_render_sliver(
        &self,
        controller: &ScrollController,
        axis: Axis,
        reverse: bool,
    ) -> Box<dyn RenderSliver> {
        self.sliver.create_render_sliver(controller, axis, reverse)
    }
}

/// Adapts an ordinary box widget into a sliver.
#[derive(Clone, TypedBuilder)]
pub struct SliverToBoxAdapter {
    #[builder(setter(into))]
    child: Widget,
}

impl SliverToBoxAdapter {
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            child: child.into(),
        }
    }
}

impl Sliver for SliverToBoxAdapter {
    fn build(&self, _: &ScrollController) -> Widget {
        self.child.clone()
    }

    fn create_render_sliver(
        &self,
        _controller: &ScrollController,
        axis: Axis,
        _reverse: bool,
    ) -> Box<dyn RenderSliver> {
        let mut sliver = BoxRenderSliver::new(self.child.clone());
        // The main axis is unbounded here, so a literal tight dimension
        // is already exact. Downstream callbacks should never see a guess
        // in preceding_scroll_extent for a box with a declared size.
        if let Some(extent) = super::scroll_views::exact_explicit_extent(&self.child, axis) {
            sliver.extent.set(extent);
            sliver.explicit_extent = true;
        }
        Box::new(sliver)
    }
}

/// A lazy variable-extent list sliver.
///
/// Use [`SliverFixedExtentList`] when every child has a known extent, or
/// [`SliverVariedExtentList`] when the extent comes from an index builder.
#[derive(Clone)]
pub struct SliverList {
    item_count: Option<usize>,
    builder: LazyBoxBuilder,
    explicit_children: bool,
    separated: bool,
    semantic_index_offset: usize,
    find_child_index: Option<FindChildIndex>,
}

impl SliverList {
    #[must_use]
    pub fn builder<W>(item_count: usize, builder: impl Fn(usize) -> W + 'static) -> Self
    where
        W: ScrollItemBuilderResult + 'static,
    {
        Self::from_lazy_builder(
            Some(item_count),
            LazyBoxBuilder::from_items(builder).recover_child_errors(false),
        )
    }

    /// A lazy SliverList whose leading cache does not need a declared count.
    /// An optional child builder can end the sequence by returning `None`.
    #[must_use]
    pub fn builder_unbounded<W>(builder: impl Fn(usize) -> W + 'static) -> Self
    where
        W: ScrollItemBuilderResult + 'static,
    {
        Self::from_lazy_builder(
            None,
            LazyBoxBuilder::from_items(builder).recover_child_errors(false),
        )
    }

    fn from_lazy_builder(item_count: Option<usize>, builder: LazyBoxBuilder) -> Self {
        Self {
            item_count,
            builder,
            explicit_children: false,
            separated: false,
            semantic_index_offset: 0,
            find_child_index: None,
        }
    }

    /// Builds a lazy item list with a separator between each pair of items.
    /// Item and separator builders both receive logical item indices.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn separated<W, S>(
        item_count: usize,
        item_builder: impl Fn(usize) -> W + 'static,
        separator_builder: impl Fn(usize) -> S + 'static,
    ) -> Self
    where
        W: Into<Widget> + 'static,
        S: Into<Widget> + 'static,
    {
        let builder = Rc::new(move |slot: usize| {
            let index = slot / 2;
            if slot.is_multiple_of(2) {
                item_builder(index).into()
            } else {
                separator_builder(index)
                    .into()
                    .without_sliver_collection_index()
            }
        });
        Self {
            separated: true,
            ..Self::from_lazy_builder(
                Some(super::scroll_views::separated_slot_count(item_count)),
                LazyBoxBuilder::Required(super::scroll_views::automatic_keep_alive_builder(
                    builder, true,
                )),
            )
        }
    }

    /// Estimates the total scroll extent from a contiguous laid-out sample.
    /// Indices are physical delegate slots, including any separators. The
    /// trailing offset is exact when the sample reaches the final slot. An
    /// open child count reports infinity; malformed known samples return None.
    #[must_use]
    pub fn estimate_max_scroll_offset(
        &self,
        first_index: usize,
        last_index: usize,
        leading_offset: f64,
        trailing_offset: f64,
    ) -> Option<f64> {
        super::layout::estimate_sliver_list_scroll_extent(
            self.item_count,
            first_index,
            last_index,
            leading_offset,
            trailing_offset,
        )
    }

    pub(super) const fn slots_per_item(&self) -> usize {
        if self.separated { 2 } else { 1 }
    }

    /// Adds an offset to the accessibility index of each logical item.
    /// Separator slots remain unindexed.
    #[must_use]
    pub fn semantic_index_offset(mut self, offset: usize) -> Self {
        self.semantic_index_offset = offset;
        self
    }

    /// Resolves the new logical position of an existing keyed item, without
    /// counting separators. This allows retained state to move with the item.
    #[must_use]
    pub fn find_item_index_callback(
        mut self,
        callback: impl Fn(&WidgetKey) -> Option<usize> + 'static,
    ) -> Self {
        let stride = self.slots_per_item();
        self.find_child_index = Some(Rc::new(move |key| callback(key)?.checked_mul(stride)));
        self
    }
}

impl SliverList {
    /// Flutter's `SliverList.list`: uses the standard static child delegate.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn list(children: impl IntoIterator<Item = impl Into<Widget>>) -> Self {
        Self::delegate(SliverChildListDelegate::new(
            children.into_iter().map(Into::into),
        ))
    }

    /// Flutter's `SliverList(delegate:)`.
    #[must_use]
    pub fn delegate(delegate: impl SliverChildDelegate + 'static) -> Self {
        let delegate: Rc<dyn SliverChildDelegate> = Rc::new(delegate);
        let explicit_children = delegate.has_explicit_children();
        let find_child_index = delegate.can_find_index_by_key().then(|| {
            let delegate = delegate.clone();
            Rc::new(move |key: &WidgetKey| delegate.find_index_by_key(key)) as FindChildIndex
        });
        let (count, builder) = lazy_delegate_builder(delegate);
        Self {
            explicit_children,
            find_child_index,
            ..Self::from_lazy_builder(count, builder)
        }
    }
}

impl Sliver for SliverList {
    fn build(&self, controller: &ScrollController) -> Widget {
        single_sliver_viewport(
            controller.clone(),
            Axis::Vertical,
            false,
            ScrollPhysics::default(),
            DEFAULT_SLIVER_CACHE_EXTENT,
            Clip::HardEdge,
            self.create_render_sliver(controller, Axis::Vertical, false),
        )
    }

    fn create_render_sliver(
        &self,
        _controller: &ScrollController,
        _axis: Axis,
        _reverse: bool,
    ) -> Box<dyn RenderSliver> {
        let index = self.item_count.map_or_else(
            || {
                MeasuredExtentIndex::new_sparse(
                    SliverChildId::MAX_LAZY_SLOTS,
                    DEFAULT_LAZY_ITEM_EXTENT,
                )
            },
            |count| MeasuredExtentIndex::new(count, DEFAULT_LAZY_ITEM_EXTENT),
        );
        let mut sliver = VariableExtentRenderSliver::from_builder(index, self.builder.clone());
        sliver.open_end_lower_bound = self.item_count.is_none().then_some(0);
        sliver.sample_scroll_extent = true;
        // When retained keys move, an unmeasured predecessor still
        // contributes to their geometry. Carry a measured uniform scale
        // across the delegate change rather than introducing fallback gaps.
        sliver.seed_uniform_placement =
            self.item_count.is_none() || self.explicit_children || self.find_child_index.is_some();
        sliver.separated = self.separated;
        sliver.semantic_index_offset = self.semantic_index_offset;
        sliver.find_child_index = self.find_child_index.clone().map(|index| ListIndexLookup {
            index,
            include_active: true,
        });
        Box::new(sliver)
    }
}

/// A lazy grid sliver driven by a [`SliverGridDelegate`].
#[derive(Clone)]
pub struct SliverGrid {
    item_count: usize,
    unbounded: bool,
    layout: GridLayoutPolicy,
    builder: LazyBoxBuilder,
    find_child_index: Option<FindChildIndex>,
}

#[derive(Clone)]
enum GridLayoutPolicy {
    Regular(SliverGridDelegate),
    Masonry(SliverGridDelegate, Masonry),
    Custom(SliverGridLayoutFactory),
}

impl SliverGrid {
    #[must_use]
    pub fn builder<W>(
        item_count: usize,
        delegate: SliverGridDelegate,
        builder: impl Fn(usize) -> W + 'static,
    ) -> Self
    where
        W: ScrollItemBuilderResult + 'static,
    {
        Self {
            item_count,
            unbounded: false,
            layout: GridLayoutPolicy::Regular(delegate),
            builder: LazyBoxBuilder::from_items(builder).recover_child_errors(false),
            find_child_index: None,
        }
    }
}

impl SliverGrid {
    /// Builds a lazy grid whose count is not supplied in advance.
    /// Returning `None` resolves the trailing edge during layout.
    #[must_use]
    pub fn builder_unbounded<W>(
        delegate: SliverGridDelegate,
        builder: impl Fn(usize) -> W + 'static,
    ) -> Self
    where
        W: ScrollItemBuilderResult + 'static,
    {
        Self {
            unbounded: true,
            ..Self::builder(SliverChildId::MAX_LAZY_SLOTS, delegate, builder)
        }
    }

    /// Resolves arbitrary tile geometry from the live sliver constraints.
    /// The child delegate supplies the count and child-building policy;
    /// only the layout's cache candidates are materialized.
    #[must_use]
    pub fn custom_layout<L: SliverGridLayout + 'static>(
        children: impl SliverChildDelegate + 'static,
        layout: impl Fn(SliverConstraints) -> L + 'static,
    ) -> Self {
        let children: Rc<dyn SliverChildDelegate> = Rc::new(children);
        let find_child_index = lazy_grid_key_lookup(&children);
        let (count, builder) = lazy_delegate_builder(children);
        Self {
            item_count: count.unwrap_or(SliverChildId::MAX_LAZY_SLOTS),
            unbounded: count.is_none(),
            layout: GridLayoutPolicy::Custom(Rc::new(move |constraints| {
                Box::new(layout(constraints))
            })),
            builder,
            find_child_index,
        }
    }

    /// Places tiles of different heights in columns. See
    /// [`GridView::masonry`]. A [`custom_layout`](Self::custom_layout) places
    /// its own tiles and ignores this.
    #[must_use]
    pub fn masonry(self) -> Self {
        self.with_masonry(Masonry::default())
    }

    /// A masonry grid whose tile heights are known before they are built.
    /// See [`GridView::masonry_extents`].
    #[must_use]
    pub fn masonry_extents(self, extent: impl Fn(usize, f32) -> f32 + 'static) -> Self {
        self.with_masonry(Masonry::with_extents(extent))
    }

    fn with_masonry(mut self, masonry: Masonry) -> Self {
        self.layout = match self.layout {
            GridLayoutPolicy::Regular(delegate) | GridLayoutPolicy::Masonry(delegate, _) => {
                GridLayoutPolicy::Masonry(delegate, masonry)
            }
            custom => custom,
        };
        self
    }

    /// Resolves the current slot of an existing keyed child on rebuild.
    #[must_use]
    pub fn find_child_index_callback(
        mut self,
        callback: impl Fn(&WidgetKey) -> Option<usize> + 'static,
    ) -> Self {
        self.find_child_index = Some(Rc::new(callback));
        self
    }

    /// Flutter's `SliverGrid.list`: tiles supplied through the static delegate.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn list(
        grid_delegate: SliverGridDelegate,
        children: impl IntoIterator<Item = impl Into<Widget>>,
    ) -> Self {
        Self::delegate(
            SliverChildListDelegate::new(children.into_iter().map(Into::into)),
            grid_delegate,
        )
    }

    /// Flutter's `SliverGrid(delegate:, gridDelegate:)`.
    #[must_use]
    pub fn delegate(
        delegate: impl SliverChildDelegate + 'static,
        grid_delegate: SliverGridDelegate,
    ) -> Self {
        let children: Rc<dyn SliverChildDelegate> = Rc::new(delegate);
        let find_child_index = lazy_grid_key_lookup(&children);
        let (count, builder) = lazy_delegate_builder(children);
        Self {
            item_count: count.unwrap_or(SliverChildId::MAX_LAZY_SLOTS),
            unbounded: count.is_none(),
            layout: GridLayoutPolicy::Regular(grid_delegate),
            builder,
            find_child_index,
        }
    }
}

impl Sliver for SliverGrid {
    fn build(&self, controller: &ScrollController) -> Widget {
        single_sliver_viewport(
            controller.clone(),
            Axis::Vertical,
            false,
            ScrollPhysics::default(),
            DEFAULT_SLIVER_CACHE_EXTENT,
            Clip::HardEdge,
            self.create_render_sliver(controller, Axis::Vertical, false),
        )
    }

    fn create_render_sliver(
        &self,
        _controller: &ScrollController,
        axis: Axis,
        _reverse: bool,
    ) -> Box<dyn RenderSliver> {
        let find_child_index = self.find_child_index.clone().map(|index| ListIndexLookup {
            index,
            include_active: true,
        });
        match &self.layout {
            GridLayoutPolicy::Regular(delegate) => {
                let mut grid = GridRenderSliver::from_builder(
                    self.item_count,
                    delegate.clone(),
                    self.builder.clone(),
                    axis,
                );
                grid.open_end_lower_bound = self.unbounded.then_some(0);
                grid.layout_keyed_tiles = find_child_index.is_some();
                grid.find_child_index = find_child_index;
                Box::new(grid)
            }
            GridLayoutPolicy::Masonry(delegate, masonry) => Box::new(MasonryRenderSliver::new(
                self.item_count,
                self.unbounded,
                delegate.clone(),
                masonry.clone(),
                self.builder.clone(),
                find_child_index,
            )),
            GridLayoutPolicy::Custom(layout) => Box::new(super::layout::CustomGridRenderSliver {
                item_count: self.item_count,
                open_end_lower_bound: self.unbounded.then_some(0),
                layout: layout.clone(),
                builder: self.builder.clone(),
                widgets: FastHashMap::default(),
                find_child_index,
            }),
        }
    }
}

/// Insets around a sliver child.
#[derive(TypedBuilder)]
pub struct SliverPadding {
    #[builder(setter(into))]
    padding: crate::EdgeInsetsGeometry,
    #[builder(default, setter(transform = |sliver: impl Sliver + 'static| {
        Some(Box::new(sliver) as Box<dyn Sliver>)
    }))]
    sliver: Option<Box<dyn Sliver>>,
}

impl SliverPadding {
    #[must_use]
    pub fn new(
        padding: impl Into<crate::EdgeInsetsGeometry>,
        sliver: impl Sliver + 'static,
    ) -> Self {
        Self {
            padding: padding.into(),
            sliver: Some(Box::new(sliver)),
        }
    }

    /// A sliver with only padding and no mounted child.
    #[must_use]
    pub const fn empty(padding: EdgeInsets) -> Self {
        Self {
            padding: crate::EdgeInsetsGeometry::Physical(padding),
            sliver: None,
        }
    }
}

impl Sliver for SliverPadding {
    fn build(&self, controller: &ScrollController) -> Widget {
        self.build_with_config(controller, Axis::Vertical, false)
    }

    fn build_with_config(
        &self,
        controller: &ScrollController,
        axis: Axis,
        reverse: bool,
    ) -> Widget {
        let child = self.sliver.as_ref().map_or_else(
            || SizedBox::shrink().into(),
            |sliver| sliver.build_with_config(controller, axis, reverse),
        );
        match self.padding {
            crate::EdgeInsetsGeometry::Physical(padding) => Padding::new(padding, child).into(),
            padding => crate::Builder::new(move |context| {
                Padding::new(
                    padding.resolve(context.text_direction().expect("validated Directionality")),
                    child.clone(),
                )
                .into()
            })
            .require_directionality(&crate::tree::DirectionRequirement {
                widget: "SliverPadding",
                reason: "resolving directional padding",
            })
            .into(),
        }
    }

    fn create_render_sliver(
        &self,
        controller: &ScrollController,
        axis: Axis,
        reverse: bool,
    ) -> Box<dyn RenderSliver> {
        Box::new(PaddingRenderSliver {
            inner: RefCell::new(self.sliver.as_ref().map_or_else(
                || Box::new(EmptyRenderSliver) as Box<dyn RenderSliver>,
                |sliver| sliver.create_render_sliver(controller, axis, reverse),
            )),
            padding: self.padding,
            safe_padding: None,
            resolved_main_axis: None,
            #[cfg(debug_assertions)]
            debug_padding: None,
        })
    }
}

/// A pinned header sliver.
#[derive(TypedBuilder)]
pub struct SliverPersistentHeader {
    #[builder(setter(transform = |height: f32| height.max(0.0)))]
    height: f32,
    #[builder(setter(into))]
    child: Widget,
    #[builder(default = false)]
    pinned: bool,
}

impl SliverPersistentHeader {
    /// Flutter `SliverPersistentHeader(delegate: ...)` with variable extents:
    /// see [`SliverResizingHeader::with_delegate`].
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn with_delegate<W>(
        min_extent: f32,
        max_extent: f32,
        build: impl Fn(f32, bool) -> W + 'static,
    ) -> SliverResizingHeader
    where
        W: Into<Widget>,
    {
        SliverResizingHeader::with_delegate(min_extent, max_extent, build)
    }

    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(height: f32, child: impl Into<Widget>) -> Self {
        Self {
            height: height.max(0.0),
            child: child.into(),
            pinned: false,
        }
    }

    #[must_use]
    pub fn pinned(mut self, pinned: bool) -> Self {
        self.pinned = pinned;
        self
    }

    #[must_use]
    pub fn height(&self) -> f32 {
        self.height
    }
}

impl Sliver for SliverPersistentHeader {
    fn build(&self, controller: &ScrollController) -> Widget {
        self.build_with_config(controller, Axis::Vertical, false)
    }

    fn build_with_config(
        &self,
        controller: &ScrollController,
        axis: Axis,
        reverse: bool,
    ) -> Widget {
        // Persistent headers have a stable sliver extent.  Keep the supplied
        // child as the retained subtree while constraining only its main-axis
        // extent; this makes `height()` affect real layout instead of being a
        // descriptor-only value.
        let child = if axis.is_horizontal() {
            SizedBox::new().width(self.height).child(self.child.clone())
        } else {
            SizedBox::new()
                .height(self.height)
                .child(self.child.clone())
        };
        Widget::persistent_header_with_config(
            controller.clone(),
            child.into(),
            axis,
            reverse,
            self.pinned,
        )
    }

    fn create_render_sliver(
        &self,
        _controller: &ScrollController,
        _axis: Axis,
        _reverse: bool,
    ) -> Box<dyn RenderSliver> {
        Box::new(HeaderRenderSliver::new(
            self.child.clone(),
            self.height,
            self.pinned,
        ))
    }
}

/// A framework-neutral app bar sliver.
#[derive(TypedBuilder)]
pub struct SliverAppBar {
    #[builder(default = 56.0, setter(transform = |height: f32| height.max(0.0)))]
    expanded_height: f32,
    #[builder(setter(into))]
    title: Widget,
    #[builder(default = true)]
    pinned: bool,
}

impl SliverAppBar {
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(title: impl Into<Widget>) -> Self {
        Self {
            expanded_height: 56.0,
            title: title.into(),
            pinned: true,
        }
    }

    #[must_use]
    pub fn expanded_height(mut self, height: f32) -> Self {
        self.expanded_height = height.max(0.0);
        self
    }

    #[must_use]
    pub fn pinned(mut self, pinned: bool) -> Self {
        self.pinned = pinned;
        self
    }
}

impl Sliver for SliverAppBar {
    fn build(&self, controller: &ScrollController) -> Widget {
        self.build_with_config(controller, Axis::Vertical, false)
    }

    fn build_with_config(
        &self,
        controller: &ScrollController,
        axis: Axis,
        reverse: bool,
    ) -> Widget {
        SliverPersistentHeader::new(self.expanded_height, self.title.clone())
            .pinned(self.pinned)
            .build_with_config(controller, axis, reverse)
    }

    fn create_render_sliver(
        &self,
        _controller: &ScrollController,
        _axis: Axis,
        _reverse: bool,
    ) -> Box<dyn RenderSliver> {
        Box::new(HeaderRenderSliver::new(
            self.title.clone(),
            self.expanded_height,
            self.pinned,
        ))
    }
}

/// A first-class CustomScrollView coordinating a sequence of slivers.
#[derive(TypedBuilder)]
pub struct CustomScrollView {
    #[builder(
        default,
        setter(transform = |slivers: impl IntoIterator<Item = Box<dyn Sliver>>| {
            slivers.into_iter().collect::<Vec<Box<dyn Sliver>>>()
        })
    )]
    slivers: Vec<Box<dyn Sliver>>,
    #[builder(default, setter(strip_option))]
    controller: Option<ScrollController>,
    #[builder(default, setter(strip_option))]
    primary: Option<bool>,
    /// Total indexed children in the semantic collection, when supplied.
    #[builder(default, setter(strip_option))]
    semantic_child_count: Option<usize>,
    #[builder(default = WidgetDefaults::DEFAULT.scroll_direction)]
    scroll_direction: Axis,
    #[builder(default = false)]
    reverse: bool,
    #[builder(default)]
    shrink_wrap: bool,
    #[builder(default, setter(strip_option))]
    physics: Option<ScrollPhysics>,
    /// Overrides the default 50-pixel line and 80%-viewport page increments.
    #[builder(default, setter(transform = |calculator: impl Fn(ScrollIncrementDetails) -> f32 + 'static| {
        Some(ScrollIncrementCalculator::new(calculator))
    }))]
    increment_calculator: Option<ScrollIncrementCalculator>,
    #[builder(
        default = ScrollCacheExtent::pixels(WidgetDefaults::DEFAULT.sliver_cache_extent),
        setter(transform = |extent: f32| ScrollCacheExtent::pixels(extent.max(0.0)))
    )]
    cache_extent: ScrollCacheExtent,
    /// Flutter `clipBehavior`; defaults to `Clip.hardEdge`.
    #[builder(default = WidgetDefaults::DEFAULT.scroll_clip_behavior)]
    clip_behavior: Clip,
    /// Flutter's keyboard dismissal policy, inherited when unset.
    #[builder(default, setter(strip_option))]
    keyboard_dismiss_behavior: Option<crate::ScrollViewKeyboardDismissBehavior>,
    /// Flutter `dragStartBehavior`; defaults to `DragStartBehavior.start`.
    #[builder(default)]
    drag_start_behavior: DragStartBehavior,
    /// Flutter `hitTestBehavior`; defaults to `HitTestBehavior.opaque`.
    #[builder(default = crate::gestures::HitTestBehavior::Opaque)]
    hit_test_behavior: crate::gestures::HitTestBehavior,
    /// Saves and restores the offset in the nearest `PageStorage`, as a
    /// Flutter scroll view keyed with a `PageStorageKey` does.
    #[builder(default, setter(strip_option))]
    page_storage_key: Option<crate::PageStorageKey>,
    /// Persists across a restoration snapshot, independently of PageStorage.
    #[builder(default, setter(transform = |id: impl Into<String>| incular_core::RestorationKey::new(id).ok()))]
    restoration_id: Option<incular_core::RestorationKey>,
    /// Flutter `paintOrder`; defaults to [`SliverPaintOrder::FirstIsTop`].
    #[builder(default)]
    paint_order: SliverPaintOrder,
    /// Flutter `center`, by index: the sliver at scroll offset zero.
    #[builder(default)]
    center: usize,
    #[builder(default, setter(transform = |key: impl Into<WidgetKey>| Some(key.into())))]
    center_key: Option<WidgetKey>,
    /// Flutter `anchor`: where offset zero sits, as a fraction of the
    /// viewport from its leading edge.
    #[builder(default)]
    anchor: f32,
}

impl Default for CustomScrollView {
    fn default() -> Self {
        Self::builder().build()
    }
}

impl CustomScrollView {
    /// Creates a CustomScrollView with a list of slivers.
    #[must_use]
    pub fn new(slivers: impl IntoIterator<Item = Box<dyn Sliver>>) -> Self {
        Self {
            slivers: slivers.into_iter().collect(),
            controller: None,
            primary: None,
            semantic_child_count: None,
            scroll_direction: WidgetDefaults::DEFAULT.scroll_direction,
            reverse: false,
            shrink_wrap: false,
            physics: None,
            clip_behavior: WidgetDefaults::DEFAULT.scroll_clip_behavior,
            keyboard_dismiss_behavior: None,
            drag_start_behavior: DragStartBehavior::Start,
            hit_test_behavior: crate::gestures::HitTestBehavior::Opaque,
            page_storage_key: None,
            restoration_id: None,
            increment_calculator: None,
            cache_extent: ScrollCacheExtent::pixels(WidgetDefaults::DEFAULT.sliver_cache_extent),
            paint_order: SliverPaintOrder::FirstIsTop,
            center: 0,
            center_key: None,
            anchor: 0.,
        }
    }

    /// Sets the scroll controller.
    #[must_use]
    pub fn controller(mut self, controller: ScrollController) -> Self {
        self.controller = Some(controller);
        self
    }

    /// Controls whether an implicit position inherits a nested primary scope.
    #[must_use]
    pub fn primary(mut self, primary: bool) -> Self {
        self.primary = Some(primary);
        self
    }

    /// Sets the total indexed child count reported to assistive technology.
    #[must_use]
    pub fn semantic_child_count(mut self, count: usize) -> Self {
        self.semantic_child_count = Some(count);
        self
    }

    /// Sets scroll direction.
    #[must_use]
    pub fn scroll_direction(mut self, direction: Axis) -> Self {
        self.scroll_direction = direction;
        self
    }

    /// Sets whether the scroll view scrolls in reverse.
    #[must_use]
    pub fn reverse(mut self, reverse: bool) -> Self {
        self.reverse = reverse;
        self
    }

    /// Sizes the viewport to the slivers along the scroll axis, within
    /// the incoming constraints. A shrink-wrapped viewport has no center sliver.
    #[must_use]
    pub fn shrink_wrap(mut self, shrink_wrap: bool) -> Self {
        self.shrink_wrap = shrink_wrap;
        self
    }

    /// Sets scroll physics.
    #[must_use]
    pub fn physics(mut self, physics: ScrollPhysics) -> Self {
        self.physics = Some(physics);
        self
    }

    /// Supplies the actual pixel increment using the invoked scrollable's metrics.
    #[must_use]
    pub fn increment_calculator(
        mut self,
        calculator: impl Fn(ScrollIncrementDetails) -> f32 + 'static,
    ) -> Self {
        self.increment_calculator = Some(ScrollIncrementCalculator::new(calculator));
        self
    }

    /// Sets how the viewport clips its content (Flutter `clipBehavior`).
    /// `Clip::None` paints children that extend past the viewport.
    #[must_use]
    pub fn clip_behavior(mut self, clip_behavior: Clip) -> Self {
        self.clip_behavior = clip_behavior;
        self
    }

    /// Sets where a scroll drag measures its start from (Flutter
    /// Whether a user-driven scroll update dismisses the keyboard.
    #[must_use]
    pub fn keyboard_dismiss_behavior(
        mut self,
        behavior: crate::ScrollViewKeyboardDismissBehavior,
    ) -> Self {
        self.keyboard_dismiss_behavior = Some(behavior);
        self
    }

    /// `dragStartBehavior`).
    #[must_use]
    pub fn drag_start_behavior(mut self, behavior: DragStartBehavior) -> Self {
        self.drag_start_behavior = behavior;
        self
    }

    /// Whether presses where no child is hit still reach the scrollable
    /// (Flutter `hitTestBehavior`, default opaque).
    #[must_use]
    pub fn hit_test_behavior(mut self, behavior: crate::gestures::HitTestBehavior) -> Self {
        self.hit_test_behavior = behavior;
        self
    }

    /// Keys this view's offset in the nearest `PageStorage` (Flutter
    /// `PageStorageKey`): with the controller's `keep_scroll_offset`, the
    /// offset survives the view being rebuilt or remounted.
    #[must_use]
    pub fn page_storage_key(mut self, key: crate::PageStorageKey) -> Self {
        self.page_storage_key = Some(key);
        self
    }

    /// Sets the amount of logical content laid out before and after the
    /// visible viewport. A nonzero cache keeps scrolling from synchronously
    /// constructing the next child at the edge.
    #[must_use]
    pub fn cache_extent(self, extent: f32) -> Self {
        self.scroll_cache_extent(ScrollCacheExtent::pixels(extent.max(0.)))
    }

    /// Sets the cache before and after the visible viewport as logical
    /// pixels or as a multiple of its current main-axis extent.
    #[must_use]
    pub fn scroll_cache_extent(mut self, extent: ScrollCacheExtent) -> Self {
        self.cache_extent = extent;
        self
    }

    /// Which sliver paints on top where slivers overlap (Flutter
    /// `CustomScrollView.paintOrder`); hit testing runs in the opposite
    /// order.
    #[must_use]
    pub fn paint_order(mut self, order: SliverPaintOrder) -> Self {
        self.paint_order = order;
        self
    }

    /// Persists this viewport's logical scroll offset in the nearest
    /// restoration scope. An invalid ID or absent scope disables it.
    #[must_use]
    pub fn restoration_id(mut self, id: impl Into<String>) -> Self {
        self.restoration_id = incular_core::RestorationKey::new(id).ok();
        self
    }

    /// Flutter `CustomScrollView.center`, naming the sliver by its index:
    /// that sliver starts at scroll offset zero, the slivers after it follow
    /// it, and the slivers before it grow in reverse from its leading edge,
    /// at negative offsets. Defaults to the first sliver; an index past the
    /// end names the last.
    #[must_use]
    pub fn center(mut self, index: usize) -> Self {
        self.center = index;
        self.center_key = None;
        self
    }

    /// Names the zero-offset sliver by key, as in Flutter. The key must
    /// identify exactly one direct sliver, not a box child inside that sliver.
    #[must_use]
    pub fn center_key(mut self, key: impl Into<WidgetKey>) -> Self {
        self.center_key = Some(key.into());
        self
    }

    /// Flutter `CustomScrollView.anchor`: where scroll offset zero sits, as
    /// a fraction of the viewport from its leading edge, clamped to
    /// `0..=1`. With `0.5` the center sliver starts mid-viewport at offset
    /// zero. Defaults to `0`.
    #[must_use]
    pub fn anchor(mut self, anchor: f32) -> Self {
        self.anchor = anchor;
        self
    }

    #[must_use]
    pub fn is_reverse(&self) -> bool {
        self.reverse
    }

    /// The explicit primary request, or None to use the inherited policy.
    #[must_use]
    pub const fn primary_setting(&self) -> Option<bool> {
        self.primary
    }

    #[must_use]
    pub fn get_scroll_direction(&self) -> Axis {
        self.scroll_direction
    }
}

impl From<CustomScrollView> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: CustomScrollView) -> Self {
        let policy = value.keyboard_dismiss_behavior;
        value
            .into_viewport(true)
            .with_sliver_keyboard_dismissal(policy)
    }
}

impl CustomScrollView {
    #[cfg_attr(debug_assertions, track_caller)]
    fn into_viewport(mut self, ambient_horizontal_axis: bool) -> Widget {
        let implicit = self.controller.is_none() && self.page_storage_key.is_none();
        let always_scrollable = ambient_horizontal_axis
            && self.physics.is_none()
            && super::scroll_views::uses_primary_scrollability(
                self.controller.is_some(),
                self.primary,
                self.scroll_direction,
            );
        let primary = if ambient_horizontal_axis {
            PrimaryScrollSelection::for_view(self.controller.is_some(), self.primary)
        } else {
            PrimaryScrollSelection::Local
        };
        let controller = super::scroll_views::scroll_view_controller(
            &mut self.controller,
            self.primary,
            self.scroll_direction,
        );
        let key = self.page_storage_key.take();
        let restoration_id = self.restoration_id.take();
        let increment_calculator = self.increment_calculator.take();
        let inherit = self
            .physics
            .is_none()
            .then_some(super::scroll_views::InheritedPhysics::Scroll);
        let mut viewport = custom_scroll_view_widget(self, ambient_horizontal_axis, primary)
            .with_scroll_increment_calculator(increment_calculator)
            .with_sliver_default_scrollability(always_scrollable);
        if let WidgetKind::SliverViewport { config } = viewport.kind_mut() {
            let config = Rc::make_mut(config);
            config.preserve_scroll_position_on_rebuild = implicit;
            config.restoration_id = restoration_id;
        }
        let viewport = super::inherit_physics(viewport, inherit)
            .written_as("CustomScrollView", crate::CreationSite::here());
        keep_scroll_offset(viewport, &controller, key)
    }
}
fn custom_scroll_view_widget(
    value: CustomScrollView,
    ambient_horizontal_axis: bool,
    primary: PrimaryScrollSelection,
) -> Widget {
    let controller = value.controller.unwrap_or_default();
    let axis = value.scroll_direction;
    let reverse = value.reverse;
    debug_assert!(
        !value.shrink_wrap || (value.center == 0 && value.center_key.is_none()),
        "a shrink-wrapped scroll view cannot specify a center sliver",
    );
    let index = value.center_key.as_ref().map_or(value.center, |key| {
        let mut matches = value
            .slivers
            .iter()
            .enumerate()
            .filter(|(_, sliver)| sliver.sliver_key() == Some(key));
        let first = matches.next();
        debug_assert!(
            first.is_some() && matches.next().is_none(),
            "Viewport center key {key:?} must identify exactly one direct sliver",
        );
        first.map_or(0, |(index, _)| index)
    });
    let center = ViewportCenter {
        index,
        anchor: if value.shrink_wrap { 0. } else { value.anchor },
    };
    let make_delegate =
        move |slivers: &[Box<dyn Sliver>], controller: &ScrollController, reverse| {
            let render_slivers = slivers
                .iter()
                .map(|sliver| sliver.create_render_sliver(controller, axis, reverse))
                .collect();
            let keys = if slivers.iter().any(|sliver| sliver.sliver_key().is_some()) {
                slivers
                    .iter()
                    .map(|sliver| sliver.sliver_key().cloned())
                    .collect()
            } else {
                Box::default()
            };
            Rc::new(SequenceViewportDelegate::centered(
                render_slivers,
                center,
                keys,
            ))
        };
    let slivers: Rc<[Box<dyn Sliver>]> = Rc::from(value.slivers);
    let delegate = make_delegate(&slivers, &controller, reverse);
    let axis_resolution = if ambient_horizontal_axis && axis == Axis::Horizontal {
        let controller = controller.clone();
        let slivers = slivers.clone();
        SliverAxisResolution::InheritedWithDelegate(Rc::new(
            geometry::AlternateSliverDelegate::new(move || {
                make_delegate(&slivers, &controller, !reverse)
            }),
        ))
    } else {
        SliverAxisResolution::Physical
    };
    let mut widget = Widget::sliver_viewport_with_delegate_options(
        controller,
        axis,
        reverse,
        value.physics.unwrap_or_default(),
        value.cache_extent.value(),
        value.shrink_wrap,
        value.clip_behavior,
        value.drag_start_behavior,
        value.hit_test_behavior,
        delegate,
    );
    if let WidgetKind::SliverViewport { config } = widget.kind_mut() {
        let config = Rc::make_mut(config);
        config.paint_order = value.paint_order;
        config.cache_extent = value.cache_extent;
        config.semantic_child_count = value.semantic_child_count;
        config.axis_resolution = axis_resolution;
        config.primary_selection = primary;
        if primary != PrimaryScrollSelection::Local {
            config.primary_delegate = Some(Rc::new(geometry::ControllerSliverDelegate::new(
                move |controller, reverse| make_delegate(&slivers, controller, reverse),
            )));
        }
    }
    widget
}

/// Underlying scroll gesture and viewport coordinator.
///
/// The axis lives with the built viewport, not here: the builder receives
/// only the controller, so a direction set on `Scrollable` could never
/// reach layout.
#[derive(Clone)]
pub struct Scrollable {
    controller: Option<ScrollController>,
    scroll_behavior: Option<Rc<crate::ScrollBehavior>>,
    hit_test_behavior: crate::HitTestBehavior,
    increment_calculator: Option<ScrollIncrementCalculator>,
    allow_primary_scroll_actions: bool,
    viewport_builder: Rc<dyn Fn(&ScrollController) -> Widget>,
}

/// A local override belongs to the builder's own viewport, not every
/// scrolling descendant of the returned widget.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ScopedScrollableBehavior {
    pub(crate) controller: ScrollController,
    pub(crate) behavior: Option<Rc<crate::ScrollBehavior>>,
    pub(crate) allow_primary_scroll_actions: bool,
}

impl ScopedScrollableBehavior {
    pub(crate) fn for_controller(
        &self,
        controller: &ScrollController,
    ) -> Option<Rc<crate::ScrollBehavior>> {
        (self.controller == *controller)
            .then(|| self.behavior.clone())
            .flatten()
    }
}

struct RetainedScrollableController(ScrollController);

impl crate::tree::RetainedState for RetainedScrollableController {
    fn rebind_revision(&self, _revision: Rc<Cell<u64>>) {}
}

impl Scrollable {
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new<W>(viewport_builder: impl Fn(&ScrollController) -> W + 'static) -> Self
    where
        W: Into<Widget> + 'static,
    {
        Self {
            controller: None,
            scroll_behavior: None,
            hit_test_behavior: crate::HitTestBehavior::Opaque,
            increment_calculator: None,
            allow_primary_scroll_actions: true,
            viewport_builder: Rc::new(move |c| viewport_builder(c).into()),
        }
    }

    #[must_use]
    pub fn controller(mut self, controller: ScrollController) -> Self {
        self.controller = Some(controller);
        self
    }

    /// Overrides the inherited scroll behavior for this viewport only.
    #[must_use]
    pub fn scroll_behavior(mut self, behavior: crate::ScrollBehavior) -> Self {
        self.scroll_behavior = Some(Rc::new(behavior));
        self
    }

    /// Controls hit testing on the builder's direct scroll viewport.
    #[must_use]
    pub fn hit_test_behavior(mut self, behavior: crate::HitTestBehavior) -> Self {
        self.hit_test_behavior = behavior;
        self
    }

    /// Whether a ScrollIntent from outside this viewport can find it via an
    /// inherited PrimaryScrollController. Defaults to true. Setting this to
    /// false does not disable actions issued by the viewport's own children,
    /// scrolling gestures, or direct controller operations.
    #[must_use]
    pub fn allow_primary_scroll_actions(mut self, allow: bool) -> Self {
        self.allow_primary_scroll_actions = allow;
        self
    }

    /// Controls action increments for the viewport returned by the builder.
    #[must_use]
    pub fn increment_calculator(
        mut self,
        calculator: impl Fn(ScrollIncrementDetails) -> f32 + 'static,
    ) -> Self {
        self.increment_calculator = Some(ScrollIncrementCalculator::new(calculator));
        self
    }
}

impl From<Scrollable> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: Scrollable) -> Self {
        let Scrollable {
            controller,
            scroll_behavior,
            hit_test_behavior,
            increment_calculator,
            allow_primary_scroll_actions,
            viewport_builder,
        } = value;
        let build = move |controller: &ScrollController| {
            let mut viewport = (viewport_builder)(controller);
            // A raw viewport defers to children. Scrollable supplies the
            // gesture surface over its owned viewport, including empty space.
            match viewport.kind_mut() {
                WidgetKind::SliverViewport { config } if config.controller == *controller => {
                    Rc::make_mut(config).hit_test_behavior = hit_test_behavior;
                }
                WidgetKind::Scroll {
                    controller: owner,
                    hit_test_behavior: behavior,
                    ..
                } if *owner == *controller => *behavior = hit_test_behavior,
                _ => {}
            }
            let viewport = match increment_calculator.clone() {
                Some(calculator)
                    if matches!(
                        viewport.kind(),
                        WidgetKind::Scroll { .. } | WidgetKind::SliverViewport { .. }
                    ) =>
                {
                    viewport.with_scroll_increment_calculator(Some(calculator))
                }
                Some(calculator) => Widget::environment_scope(
                    ScopedScrollIncrement {
                        controller: controller.clone(),
                        calculator,
                    },
                    viewport,
                ),
                None => viewport,
            };
            Widget::environment_scope(
                ScopedScrollableBehavior {
                    controller: controller.clone(),
                    behavior: scroll_behavior.clone(),
                    allow_primary_scroll_actions,
                },
                viewport,
            )
        };
        match controller {
            Some(controller) => build(&controller),
            None => Widget::retained_builder(
                |_| RetainedScrollableController(ScrollController::new()),
                move |state, _, _| build(&state.0),
                false,
            ),
        }
    }
}

type NestedHeaderBuilder =
    Rc<dyn for<'a> Fn(&crate::BuildContext<'a>, bool) -> Vec<Box<dyn Sliver>>>;

/// Coordinates outer and inner scroll views with sliver headers.
#[derive(TypedBuilder)]
pub struct NestedScrollView {
    #[builder(default, setter(strip_option))]
    controller: Option<ScrollController>,
    #[builder(
        default,
        setter(transform = |slivers: impl IntoIterator<Item = Box<dyn Sliver>>| {
            slivers.into_iter().collect::<Vec<Box<dyn Sliver>>>()
        })
    )]
    header_slivers: Vec<Box<dyn Sliver>>,
    #[builder(default, setter(skip))]
    header_builder: Option<NestedHeaderBuilder>,
    #[builder(setter(into))]
    body: Widget,
    /// Flutter `NestedScrollView.floatHeaderSlivers`.
    #[builder(default)]
    float_header_slivers: bool,
    #[builder(default = WidgetDefaults::DEFAULT.scroll_clip_behavior)]
    clip_behavior: Clip,
    #[builder(default, setter(strip_option))]
    physics: Option<ScrollPhysics>,
    #[builder(default, setter(transform = |id: impl Into<String>| incular_core::RestorationKey::new(id).ok()))]
    restoration_id: Option<incular_core::RestorationKey>,
}

impl NestedScrollView {
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(
        header_slivers: impl IntoIterator<Item = Box<dyn Sliver>>,
        body: impl Into<Widget>,
    ) -> Self {
        Self {
            controller: None,
            header_slivers: header_slivers.into_iter().collect(),
            header_builder: None,
            body: body.into(),
            float_header_slivers: false,
            clip_behavior: WidgetDefaults::DEFAULT.scroll_clip_behavior,
            physics: None,
            restoration_id: None,
        }
    }

    /// Rebuilds the header slivers with the current inner-body scroll state.
    /// The flag becomes true once the attached inner position moves past its
    /// leading extent; collapsing only the outer header leaves it false.
    #[must_use]
    pub fn header_sliver_builder(
        mut self,
        builder: impl for<'a> Fn(&crate::BuildContext<'a>, bool) -> Vec<Box<dyn Sliver>> + 'static,
    ) -> Self {
        self.header_builder = Some(Rc::new(builder));
        self
    }

    /// The outer (header) position. The body's scroll view is the inner
    /// position; drags and flings are coordinated between the two as
    /// Flutter's `_NestedScrollCoordinator` does.
    #[must_use]
    pub fn controller(mut self, controller: ScrollController) -> Self {
        self.controller = Some(controller);
        self
    }

    /// Saves the outer position independently of the body's restoration ID.
    #[must_use]
    pub fn restoration_id(mut self, id: impl Into<String>) -> Self {
        self.restoration_id = incular_core::RestorationKey::new(id).ok();
        self
    }

    /// Flutter `floatHeaderSlivers`: a drag back moves the header before the
    /// body returns to its start.
    #[must_use]
    pub fn float_header_slivers(mut self, float: bool) -> Self {
        self.float_header_slivers = float;
        self
    }
    /// Overrides the outer viewport's physics. An inner scrollable can
    /// still specify its own policy.
    #[must_use]
    pub fn physics(mut self, physics: ScrollPhysics) -> Self {
        self.physics = Some(physics);
        self
    }

    /// Sets how the outer viewport clips overflowing ink.
    #[must_use]
    pub fn clip_behavior(mut self, behavior: Clip) -> Self {
        self.clip_behavior = behavior;
        self
    }
}

impl From<NestedScrollView> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: NestedScrollView) -> Self {
        let controller = value.controller.unwrap_or_default();
        // Scope just the body: its first mounted vertical position is
        // available even when the initial gesture lands over the header.
        let coordinator = controller.nested_outer_coordinator().unwrap_or_else(|| {
            incular_scroll::NestedScrollViewCoordinator::new(value.float_header_slivers)
        });
        coordinator.set_float_header_slivers(value.float_header_slivers);
        coordinator.attach_outer(&controller);
        let body = Widget::environment_scope(coordinator.clone(), value.body);
        let Some(builder) = value.header_builder else {
            return build_nested_viewport(
                value.header_slivers,
                body,
                controller,
                value.clip_behavior,
                value.physics,
                value.restoration_id,
            )
            .written_as("NestedScrollView", crate::CreationSite::here());
        };
        let revision = Rc::new(std::cell::Cell::<u64>::new(0));
        let inner_scrolled = Rc::new(std::cell::Cell::new(false));
        let dynamic_viewport = Widget::stateful_builder(revision.clone(), {
            let inner_scrolled = inner_scrolled.clone();
            let (clip, physics) = (value.clip_behavior, value.physics);
            let restoration_id = value.restoration_id;
            move |context| {
                build_nested_viewport(
                    builder(context, inner_scrolled.get()),
                    body.clone(),
                    controller.clone(),
                    clip,
                    physics,
                    restoration_id.clone(),
                )
            }
        });
        let widget: Widget = NotificationListener::new(dynamic_viewport)
            .on_notification(move |_| {
                let next = coordinator.inner().is_some_and(|inner| {
                    inner.has_clients() && inner.offset() > inner.min_offset()
                });
                if inner_scrolled.replace(next) != next {
                    revision.set(
                        revision
                            .get()
                            .checked_add(1)
                            .expect("nested header revision exhausted"),
                    );
                }
                false
            })
            .into();
        widget.written_as("NestedScrollView", crate::CreationSite::here())
    }
}

fn build_nested_viewport(
    mut headers: Vec<Box<dyn Sliver>>,
    body: Widget,
    controller: ScrollController,
    clip: Clip,
    physics: Option<ScrollPhysics>,
    restoration_id: Option<incular_core::RestorationKey>,
) -> Widget {
    // Flutter `NestedScrollView._buildSlivers`: the body fills the
    // remaining viewport as a scroll body.
    headers.push(Box::new(SliverFillRemaining::new(body)));
    let mut viewport = CustomScrollView::new(headers)
        .controller(controller)
        .clip_behavior(clip);
    if let Some(physics) = physics {
        viewport = viewport.physics(physics);
    }
    Widget::from(viewport)
        .with_sliver_restoration_id(restoration_id)
        .written_as("NestedScrollView", crate::CreationSite::default())
}

/// A viewport bounding visible slivers.
#[derive(TypedBuilder)]
pub struct Viewport {
    #[builder(
        default,
        setter(transform = |slivers: impl IntoIterator<Item = Box<dyn Sliver>>| {
            slivers.into_iter().collect::<Vec<Box<dyn Sliver>>>()
        })
    )]
    slivers: Vec<Box<dyn Sliver>>,
    #[builder(default, setter(strip_option))]
    controller: Option<ScrollController>,
    #[builder(default = ScrollCacheExtent::pixels(WidgetDefaults::DEFAULT.sliver_cache_extent))]
    scroll_cache_extent: ScrollCacheExtent,
    #[builder(default = WidgetDefaults::DEFAULT.scroll_direction)]
    axis_direction: Axis,
    #[builder(default, setter(strip_option))]
    cross_axis_direction: Option<AxisDirection>,
    #[builder(default)]
    reverse: bool,
    #[builder(default = WidgetDefaults::DEFAULT.scroll_clip_behavior)]
    clip_behavior: Clip,
    /// Flutter `Viewport.paintOrder`; defaults to `firstIsTop`.
    #[builder(default)]
    paint_order: SliverPaintOrder,
    /// Flutter `Viewport.center`, by index.
    #[builder(default)]
    center: usize,
    #[builder(default, setter(transform = |key: impl Into<WidgetKey>| Some(key.into())))]
    center_key: Option<WidgetKey>,
    /// Flutter `Viewport.anchor`.
    #[builder(default)]
    anchor: f32,
}

impl Default for Viewport {
    fn default() -> Self {
        Self::builder().build()
    }
}

impl Viewport {
    /// The framework tag marking the immediate semantic children of a sliver
    /// viewport. Transparent layout wrappers carry it to the next node.
    #[must_use]
    pub fn use_two_pane_semantics_tag() -> &'static incular_semantics::SemanticsTag {
        static TAG: std::sync::OnceLock<incular_semantics::SemanticsTag> =
            std::sync::OnceLock::new();
        TAG.get_or_init(|| incular_semantics::SemanticsTag::new("RenderViewport.twoPane"))
    }

    /// The framework tag for immediate semantic children that stay outside
    /// the scrolling pane (for example a pinned header at the viewport edge).
    #[must_use]
    pub fn exclude_from_scrolling_tag() -> &'static incular_semantics::SemanticsTag {
        static TAG: std::sync::OnceLock<incular_semantics::SemanticsTag> =
            std::sync::OnceLock::new();
        TAG.get_or_init(|| {
            incular_semantics::SemanticsTag::new("RenderViewport.excludeFromScrolling")
        })
    }

    #[must_use]
    pub fn new(slivers: impl IntoIterator<Item = Box<dyn Sliver>>) -> Self {
        Self {
            slivers: slivers.into_iter().collect(),
            controller: None,
            scroll_cache_extent: ScrollCacheExtent::pixels(
                WidgetDefaults::DEFAULT.sliver_cache_extent,
            ),
            axis_direction: WidgetDefaults::DEFAULT.scroll_direction,
            cross_axis_direction: None,
            reverse: false,
            clip_behavior: WidgetDefaults::DEFAULT.scroll_clip_behavior,
            paint_order: SliverPaintOrder::FirstIsTop,
            center: 0,
            center_key: None,
            anchor: 0.,
        }
    }

    /// Uses a fixed position, independent of the viewport's content range.
    #[must_use]
    pub fn offset(self, offset: incular_scroll::ViewportOffset) -> Self {
        self.controller(offset.into_controller())
    }

    #[must_use]
    pub fn controller(mut self, controller: ScrollController) -> Self {
        self.controller = Some(controller);
        self
    }

    /// Sets the viewport's offscreen cache and semantic reach, in
    /// logical pixels or multiples of the viewport's main-axis extent.
    #[must_use]
    pub fn scroll_cache_extent(mut self, extent: ScrollCacheExtent) -> Self {
        self.scroll_cache_extent = extent;
        self
    }

    #[must_use]
    pub fn axis_direction(mut self, axis: Axis) -> Self {
        self.axis_direction = axis;
        self
    }

    /// Sets which physical direction runs across the scrolling axis.
    /// When unset, horizontal viewports use Down and vertical viewports
    /// follow the ambient text direction.
    #[must_use]
    pub fn cross_axis_direction(mut self, direction: AxisDirection) -> Self {
        self.cross_axis_direction = Some(direction);
        self
    }

    /// The explicit cross-axis override; None uses the ambient default.
    #[must_use]
    pub const fn get_cross_axis_direction(&self) -> Option<AxisDirection> {
        self.cross_axis_direction
    }

    /// Lays slivers from the trailing edge: left for a horizontal
    /// viewport or up for a vertical viewport.
    #[must_use]
    pub fn reverse(mut self, reverse: bool) -> Self {
        self.reverse = reverse;
        self
    }

    /// Which sliver paints on top where slivers overlap (Flutter
    /// `Viewport.paintOrder`).
    #[must_use]
    pub fn paint_order(mut self, order: SliverPaintOrder) -> Self {
        self.paint_order = order;
        self
    }

    /// Flutter `Viewport.center`, naming the sliver by its index: see
    /// [`CustomScrollView::center`].
    #[must_use]
    pub fn center(mut self, index: usize) -> Self {
        self.center = index;
        self.center_key = None;
        self
    }

    /// Names the zero-offset sliver by key, as in Flutter. The key must
    /// identify exactly one direct sliver, not a box child inside that sliver.
    #[must_use]
    pub fn center_key(mut self, key: impl Into<WidgetKey>) -> Self {
        self.center_key = Some(key.into());
        self
    }

    /// Flutter `Viewport.anchor`: see [`CustomScrollView::anchor`].
    #[must_use]
    pub fn anchor(mut self, anchor: f32) -> Self {
        self.anchor = anchor;
        self
    }

    #[must_use]
    pub fn get_axis_direction(&self) -> Axis {
        self.axis_direction
    }

    /// Configures how content that overflows the viewport is clipped.
    /// Defaults to hard-edge clipping.
    #[must_use]
    pub fn clip_behavior(mut self, behavior: Clip) -> Self {
        self.clip_behavior = behavior;
        self
    }

    #[must_use]
    pub const fn get_clip_behavior(&self) -> Clip {
        self.clip_behavior
    }
}

impl From<Viewport> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: Viewport) -> Self {
        let controller = value.controller.unwrap_or_default();
        let fixed = controller.is_fixed_viewport_offset();
        let mut view = CustomScrollView::new(value.slivers)
            .scroll_direction(value.axis_direction)
            .reverse(value.reverse)
            .controller(controller)
            .scroll_cache_extent(value.scroll_cache_extent)
            .paint_order(value.paint_order)
            .center(value.center)
            .anchor(value.anchor)
            .clip_behavior(value.clip_behavior)
            // RenderViewport itself is not the opaque Scrollable surface.
            // Space between sliver children exposes the underlying hit path.
            .hit_test_behavior(crate::gestures::HitTestBehavior::DeferToChild);
        view.center_key = value.center_key;
        if fixed {
            view = view.physics(ScrollPhysics::NEVER_SCROLLABLE);
        }
        view.into_viewport(false)
            .with_sliver_cross_axis_direction(value.cross_axis_direction)
            .written_as("Viewport", crate::CreationSite::here())
    }
}

/// A viewport that sizes itself to its slivers along the main axis (Flutter
/// `ShrinkWrappingViewport`). It has no center: content starts at offset zero.
#[derive(TypedBuilder)]
pub struct ShrinkWrappingViewport {
    #[builder(
        default,
        setter(transform = |slivers: impl IntoIterator<Item = Box<dyn Sliver>>| {
            slivers.into_iter().collect::<Vec<Box<dyn Sliver>>>()
        })
    )]
    slivers: Vec<Box<dyn Sliver>>,
    #[builder(default, setter(strip_option))]
    controller: Option<ScrollController>,
    #[builder(default = WidgetDefaults::DEFAULT.scroll_direction)]
    axis_direction: Axis,
    #[builder(default, setter(strip_option))]
    cross_axis_direction: Option<AxisDirection>,
    #[builder(default)]
    reverse: bool,
    #[builder(default = WidgetDefaults::DEFAULT.scroll_clip_behavior)]
    clip_behavior: Clip,
}

impl Default for ShrinkWrappingViewport {
    fn default() -> Self {
        Self::builder().build()
    }
}

impl ShrinkWrappingViewport {
    #[must_use]
    pub fn new(slivers: impl IntoIterator<Item = Box<dyn Sliver>>) -> Self {
        Self {
            slivers: slivers.into_iter().collect(),
            controller: None,
            axis_direction: WidgetDefaults::DEFAULT.scroll_direction,
            cross_axis_direction: None,
            reverse: false,
            clip_behavior: WidgetDefaults::DEFAULT.scroll_clip_behavior,
        }
    }

    /// The position this viewport shows (Flutter `offset`).
    /// Uses a fixed position, independent of the viewport's content range.
    #[must_use]
    pub fn offset(self, offset: incular_scroll::ViewportOffset) -> Self {
        self.controller(offset.into_controller())
    }

    #[must_use]
    pub fn controller(mut self, controller: ScrollController) -> Self {
        self.controller = Some(controller);
        self
    }

    /// The main axis (Flutter `axisDirection`'s axis).
    #[must_use]
    pub fn axis_direction(mut self, axis: Axis) -> Self {
        self.axis_direction = axis;
        self
    }

    /// Sets which physical direction runs across the scrolling axis.
    /// When unset, horizontal viewports use Down and vertical viewports
    /// follow the ambient text direction.
    #[must_use]
    pub fn cross_axis_direction(mut self, direction: AxisDirection) -> Self {
        self.cross_axis_direction = Some(direction);
        self
    }

    /// The explicit cross-axis override; None uses the ambient default.
    #[must_use]
    pub const fn get_cross_axis_direction(&self) -> Option<AxisDirection> {
        self.cross_axis_direction
    }

    /// Whether offset zero is at the far end of the axis (Flutter
    /// `AxisDirection.up` or `left`).
    #[must_use]
    pub fn reverse(mut self, reverse: bool) -> Self {
        self.reverse = reverse;
        self
    }

    /// Configures how content that overflows the viewport is clipped.
    /// Defaults to hard-edge clipping.
    #[must_use]
    pub fn clip_behavior(mut self, behavior: Clip) -> Self {
        self.clip_behavior = behavior;
        self
    }

    #[must_use]
    pub const fn get_clip_behavior(&self) -> Clip {
        self.clip_behavior
    }
}

impl From<ShrinkWrappingViewport> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: ShrinkWrappingViewport) -> Self {
        let controller = value.controller.unwrap_or_default();
        let physics = if controller.is_fixed_viewport_offset() {
            ScrollPhysics::NEVER_SCROLLABLE
        } else {
            ScrollPhysics::default()
        };
        let (axis, reverse) = (value.axis_direction, value.reverse);
        let render_slivers = value
            .slivers
            .iter()
            .map(|sliver| sliver.create_render_sliver(&controller, axis, reverse))
            .collect();
        Widget::sliver_viewport_with_delegate_options(
            controller,
            axis,
            reverse,
            physics,
            DEFAULT_SLIVER_CACHE_EXTENT,
            true,
            value.clip_behavior,
            DragStartBehavior::Start,
            // The raw viewport has no self hit, unlike a Scrollable.
            crate::gestures::HitTestBehavior::DeferToChild,
            Rc::new(SequenceViewportDelegate::new(render_slivers)),
        )
        .written_as("ShrinkWrappingViewport", crate::CreationSite::here())
        .with_sliver_cross_axis_direction(value.cross_axis_direction)
    }
}

/// Places every child sequentially along an unbounded main axis, stretching
/// each child to the available cross-axis extent.
#[derive(Clone, Debug, PartialEq, TypedBuilder)]
pub struct ListBody {
    #[builder(default = Axis::Vertical)]
    main_axis: Axis,
    #[builder(default)]
    reverse: bool,
    #[builder(default, setter(transform = |children: impl IntoIterator<Item = impl Into<Widget>>| {
        children.into_iter().map(Into::into).collect::<Vec<Widget>>()
    }))]
    children: Vec<Widget>,
}

impl Default for ListBody {
    fn default() -> Self {
        Self::builder().build()
    }
}

impl ListBody {
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(children: impl IntoIterator<Item = impl Into<Widget>>) -> Self {
        Self {
            main_axis: Axis::Vertical,
            reverse: false,
            children: crate::util::widgets(children),
        }
    }

    #[must_use]
    pub fn main_axis(mut self, axis: Axis) -> Self {
        self.main_axis = axis;
        self
    }

    /// Flips the placement direction without changing the order of the children.
    #[must_use]
    pub fn reverse(mut self, reverse: bool) -> Self {
        self.reverse = reverse;
        self
    }
}

impl From<ListBody> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: ListBody) -> Self {
        Widget::from_kind(WidgetKind::ListBody {
            axis: value.main_axis,
            reverse: value.reverse,
            children: value.children,
        })
    }
}

/// Sliver list with fixed item extents.
pub struct SliverFixedExtentList {
    item_count: usize,
    item_extent: f32,
    builder: LazyBoxBuilder,
    unbounded: bool,
    find_child_index: Option<ListIndexLookup>,
    estimate_scroll_extent: Option<FixedSliverExtentEstimate>,
}

impl SliverFixedExtentList {
    /// Flutter's `SliverFixedExtentList.list`: supplied children share an extent.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn list(item_extent: f32, children: impl IntoIterator<Item = impl Into<Widget>>) -> Self {
        Self::delegate(
            item_extent,
            SliverChildListDelegate::new(children.into_iter().map(Into::into)),
        )
    }

    /// A fixed list whose child builder and wrapping policies are delegated.
    #[must_use]
    pub fn delegate(item_extent: f32, delegate: impl SliverChildDelegate + 'static) -> Self {
        let delegate: Rc<dyn SliverChildDelegate> = Rc::new(delegate);
        let find_child_index = delegate.can_find_index_by_key().then(|| {
            let delegate = delegate.clone();
            let include_active = !delegate.has_explicit_children();
            ListIndexLookup {
                index: Rc::new(move |key| delegate.find_index_by_key(key)),
                include_active,
            }
        });
        let (count, builder) = lazy_delegate_builder(delegate);
        Self {
            item_count: count.unwrap_or(SliverChildId::MAX_LAZY_SLOTS),
            item_extent: finite_non_negative(item_extent),
            builder,
            unbounded: count.is_none(),
            find_child_index,
            estimate_scroll_extent: None,
        }
    }

    /// A lazy fixed list with a declared or initially unknown child count.
    /// An absent trailing child ends the list; an absent child encountered
    /// while prepending to retained rows corrects their scroll position.
    /// Both cases are discovered lazily as the viewport reaches them.
    #[must_use]
    pub fn builder<W>(
        item_extent: f32,
        child_count: Option<usize>,
        build: impl Fn(usize) -> W + 'static,
    ) -> Self
    where
        W: ScrollItemBuilderResult + 'static,
    {
        // The leaf IDs reserve the highest 65,536 slots for semantics.
        Self {
            item_count: child_count.unwrap_or(SliverChildId::MAX_LAZY_SLOTS),
            item_extent: finite_non_negative(item_extent),
            builder: LazyBoxBuilder::from_items(build)
                .recover_child_errors(false)
                .with_automatic_keep_alive(true),
            unbounded: child_count.is_none(),
            find_child_index: None,
            estimate_scroll_extent: None,
        }
    }

    /// Resolves keyed rows to their new indices when the delegate changes.
    #[must_use]
    pub fn find_child_index_callback(
        mut self,
        lookup: impl Fn(&WidgetKey) -> Option<usize> + 'static,
    ) -> Self {
        self.find_child_index = Some(ListIndexLookup {
            index: Rc::new(lookup),
            include_active: true,
        });
        self
    }

    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new<W>(
        item_count: usize,
        item_extent: f32,
        builder: impl Fn(usize) -> W + 'static,
    ) -> Self
    where
        W: Into<Widget> + 'static,
    {
        Self {
            item_count,
            item_extent: finite_non_negative(item_extent),
            builder: LazyBoxBuilder::Required(Rc::new(
                super::lazy_builders::recover_required_builder(false, builder),
            )),
            unbounded: false,
            find_child_index: None,
            estimate_scroll_extent: None,
        }
    }

    /// Supplies a finite custom estimate for the scroll range. Layout
    /// validates that it is a whole number of item extents, allowing
    /// floating-point rounding as Flutter's fixed-extent adaptor does.
    #[must_use]
    pub fn estimate_max_scroll_offset(
        mut self,
        estimate: impl Fn(FixedExtentSliverMetrics) -> f64 + 'static,
    ) -> Self {
        self.estimate_scroll_extent = Some(Rc::new(estimate));
        self
    }

    /// Returns index and extent queries using this list's own item extent.
    #[must_use]
    pub fn extent_metrics(&self) -> FixedExtentSliverMetrics {
        FixedExtentSliverMetrics::new(self.item_count, f64::from(self.item_extent))
    }
}

impl Sliver for SliverFixedExtentList {
    fn build(&self, controller: &ScrollController) -> Widget {
        single_sliver_viewport(
            controller.clone(),
            Axis::Vertical,
            false,
            ScrollPhysics::default(),
            DEFAULT_SLIVER_CACHE_EXTENT,
            Clip::HardEdge,
            self.create_render_sliver(controller, Axis::Vertical, false),
        )
    }

    fn create_render_sliver(
        &self,
        _controller: &ScrollController,
        _axis: Axis,
        _reverse: bool,
    ) -> Box<dyn RenderSliver> {
        let mut sliver = FixedExtentRenderSliver::from_builder(
            self.item_count,
            self.item_extent,
            self.builder.clone(),
        );
        sliver.open_end_lower_bound = self.unbounded.then_some(0);
        sliver.find_child_index = self.find_child_index.clone();
        sliver.estimate_scroll_extent = self.estimate_scroll_extent.clone();
        Box::new(sliver)
    }
}

/// Sliver list with variable item extents.
pub struct SliverVariedExtentList {
    item_count: usize,
    extent_builder: Rc<dyn Fn(usize) -> f32>,
    item_builder: Rc<dyn Fn(usize) -> Widget>,
}

impl SliverVariedExtentList {
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new<W>(
        item_count: usize,
        extent_builder: impl Fn(usize) -> f32 + 'static,
        item_builder: impl Fn(usize) -> W + 'static,
    ) -> Self
    where
        W: Into<Widget> + 'static,
    {
        Self {
            item_count,
            extent_builder: Rc::new(extent_builder),
            item_builder: Rc::new(super::lazy_builders::recover_required_builder(
                false,
                item_builder,
            )),
        }
    }

    #[must_use]
    pub fn extent_builder(&self) -> &Rc<dyn Fn(usize) -> f32> {
        &self.extent_builder
    }

    /// Creates a varied-extent sliver whose item callback receives live
    /// scroll, preceding, viewport and cross-axis dimensions.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn with_layout_dimensions<W>(
        item_count: usize,
        extent_builder: impl Fn(usize, incular_scroll::SliverLayoutDimensions) -> Option<f32> + 'static,
        item_builder: impl Fn(usize) -> W + 'static,
    ) -> impl Sliver
    where
        W: Into<Widget> + 'static,
    {
        SliverWithLayoutExtents {
            item_count,
            extents: Rc::new(extent_builder),
            builder: Rc::new(super::lazy_builders::recover_required_builder(
                false,
                item_builder,
            )),
        }
    }
}

struct SliverWithLayoutExtents {
    item_count: usize,
    extents: ExtentForLayout,
    builder: Rc<dyn Fn(usize) -> Widget>,
}

impl Sliver for SliverWithLayoutExtents {
    fn build(&self, controller: &ScrollController) -> Widget {
        single_sliver_viewport(
            controller.clone(),
            Axis::Vertical,
            false,
            ScrollPhysics::default(),
            DEFAULT_SLIVER_CACHE_EXTENT,
            Clip::HardEdge,
            self.create_render_sliver(controller, Axis::Vertical, false),
        )
    }

    fn create_render_sliver(
        &self,
        _controller: &ScrollController,
        _axis: Axis,
        _reverse: bool,
    ) -> Box<dyn RenderSliver> {
        Box::new(super::layout::LayoutExtentRenderSliver::new(
            self.item_count,
            self.extents.clone(),
            self.builder.clone(),
        ))
    }
}

impl Sliver for SliverVariedExtentList {
    fn build(&self, controller: &ScrollController) -> Widget {
        single_sliver_viewport(
            controller.clone(),
            Axis::Vertical,
            false,
            ScrollPhysics::default(),
            DEFAULT_SLIVER_CACHE_EXTENT,
            Clip::HardEdge,
            self.create_render_sliver(controller, Axis::Vertical, false),
        )
    }

    fn create_render_sliver(
        &self,
        _controller: &ScrollController,
        _axis: Axis,
        _reverse: bool,
    ) -> Box<dyn RenderSliver> {
        let index = MeasuredExtentIndex::with_estimates(
            self.item_count,
            DEFAULT_LAZY_ITEM_EXTENT,
            |index| (self.extent_builder)(index),
        );
        let mut sliver = VariableExtentRenderSliver::new(index, self.item_builder.clone());
        sliver.tight_main_extent = true;
        Box::new(sliver)
    }
}

/// Sliver list taking extent from a prototype widget.
pub struct SliverPrototypeExtentList {
    item_count: usize,
    prototype_item: Widget,
    builder: LazyBoxBuilder,
    unbounded: bool,
    find_child_index: Option<ListIndexLookup>,
}

impl SliverPrototypeExtentList {
    /// A counted list using a required row builder, without delegate wrappers.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new<W>(
        item_count: usize,
        prototype_item: impl Into<Widget>,
        builder: impl Fn(usize) -> W + 'static,
    ) -> Self
    where
        W: Into<Widget> + 'static,
    {
        Self {
            item_count,
            prototype_item: prototype_item.into(),
            builder: LazyBoxBuilder::Required(Rc::new(
                super::lazy_builders::recover_required_builder(false, builder),
            )),
            unbounded: false,
            find_child_index: None,
        }
    }

    /// Flutter-style lazy builder with an optional child count and standard
    /// repaint, keep-alive and semantic-index wrappers.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn builder<W>(
        prototype_item: impl Into<Widget>,
        item_count: Option<usize>,
        build: impl Fn(usize) -> W + 'static,
    ) -> Self
    where
        W: ScrollItemBuilderResult + 'static,
    {
        let delegate = SliverChildBuilderDelegate::new(move |i| build(i).into_scroll_item());
        let delegate = match item_count {
            Some(count) => delegate.child_count(count),
            None => delegate,
        };
        Self::delegate(prototype_item, delegate)
    }

    /// Lays out an explicit sequence with the prototype's measured extent.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn list(
        prototype_item: impl Into<Widget>,
        children: impl IntoIterator<Item = impl Into<Widget>>,
    ) -> Self {
        Self::delegate(
            prototype_item,
            SliverChildListDelegate::new(children.into_iter().map(Into::into)),
        )
    }

    /// Delegates child creation, retention and wrapping.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn delegate(
        prototype_item: impl Into<Widget>,
        delegate: impl SliverChildDelegate + 'static,
    ) -> Self {
        let delegate: Rc<dyn SliverChildDelegate> = Rc::new(delegate);
        let find_child_index = delegate.can_find_index_by_key().then(|| {
            let include_active = !delegate.has_explicit_children();
            let delegate = delegate.clone();
            ListIndexLookup {
                index: Rc::new(move |key| delegate.find_index_by_key(key)),
                include_active,
            }
        });
        let (count, builder) = lazy_delegate_builder(delegate);
        Self {
            item_count: count.unwrap_or(SliverChildId::MAX_LAZY_SLOTS),
            prototype_item: prototype_item.into(),
            builder,
            unbounded: count.is_none(),
            find_child_index,
        }
    }

    #[must_use]
    pub fn prototype_item(&self) -> &Widget {
        &self.prototype_item
    }
}

impl Sliver for SliverPrototypeExtentList {
    fn build(&self, controller: &ScrollController) -> Widget {
        single_sliver_viewport(
            controller.clone(),
            Axis::Vertical,
            false,
            ScrollPhysics::default(),
            DEFAULT_SLIVER_CACHE_EXTENT,
            Clip::HardEdge,
            self.create_render_sliver(controller, Axis::Vertical, false),
        )
    }

    fn create_render_sliver(
        &self,
        _controller: &ScrollController,
        _axis: Axis,
        _reverse: bool,
    ) -> Box<dyn RenderSliver> {
        let mut sliver = FixedExtentRenderSliver::from_prototype_builder(
            self.item_count,
            self.prototype_item.clone(),
            self.builder.clone(),
        );
        sliver.open_end_lower_bound = self.unbounded.then_some(0);
        sliver.find_child_index = self.find_child_index.clone();
        Box::new(sliver)
    }
}

/// Sliver filling remaining viewport space.
///
/// With `has_scroll_body(false)` and [`fill_overscroll`](Self::fill_overscroll)
/// enabled, the child also fills the leading or trailing overscroll area of
/// bouncing physics, as Flutter's `SliverFillRemaining(fillOverscroll: true)`.
#[derive(TypedBuilder)]
pub struct SliverFillRemaining {
    #[builder(setter(into))]
    child: Widget,
    #[builder(default = true)]
    has_scroll_body: bool,
    #[builder(default)]
    fill_overscroll: bool,
}

impl SliverFillRemaining {
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            child: child.into(),
            has_scroll_body: true,
            fill_overscroll: false,
        }
    }

    #[must_use]
    pub fn has_scroll_body(mut self, has_scroll_body: bool) -> Self {
        self.has_scroll_body = has_scroll_body;
        self
    }

    /// Lets a non-scrolling child extend into overscroll (Flutter's
    /// `fillOverscroll`). Has no effect when `has_scroll_body` is true.
    #[must_use]
    pub fn fill_overscroll(mut self, fill_overscroll: bool) -> Self {
        self.fill_overscroll = fill_overscroll;
        self
    }

    #[must_use]
    pub fn is_scroll_body(&self) -> bool {
        self.has_scroll_body
    }
}

impl Sliver for SliverFillRemaining {
    fn build(&self, _controller: &ScrollController) -> Widget {
        self.child.clone()
    }

    fn create_render_sliver(
        &self,
        _controller: &ScrollController,
        _axis: Axis,
        _reverse: bool,
    ) -> Box<dyn RenderSliver> {
        Box::new(FillRemainingRenderSliver {
            child: self.child.clone(),
            has_scroll_body: self.has_scroll_body,
            fill_overscroll: self.fill_overscroll,
        })
    }
}

/// Sliver with children each filling the entire viewport.
#[derive(TypedBuilder)]
#[builder(builder_method(name = typed_builder))]
pub struct SliverFillViewport {
    #[builder(default, setter(transform = |children: impl IntoIterator<Item = impl Into<Widget>>| {
        Rc::new(children.into_iter().map(Into::into).collect::<Vec<Widget>>())
    }))]
    children: Rc<Vec<Widget>>,
    #[builder(default, setter(skip))]
    builder: Option<LazyBoxBuilder>,
    #[builder(default, setter(skip))]
    item_count: Option<usize>,
    #[builder(default, setter(skip))]
    find_child_index: Option<FindChildIndex>,
    #[builder(default = 1.0, setter(transform = |fraction: f32| fraction.max(0.01)))]
    viewport_fraction: f32,
    #[builder(default = WidgetDefaults::DEFAULT.sliver_fill_viewport_extent, setter(transform = |extent: f32| extent.max(1.0)))]
    fallback_extent: f32,
    /// Flutter `padEnds`: insets the first and last children by half the
    /// space `viewport_fraction` leaves unused. Defaults to true.
    #[builder(default = true)]
    pad_ends: bool,
    /// Includes retained cached pages in accessibility. Defaults to true.
    #[builder(default = true)]
    allow_implicit_scrolling: bool,
}

impl Default for SliverFillViewport {
    fn default() -> Self {
        Self::typed_builder().build()
    }
}

impl SliverFillViewport {
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(children: impl IntoIterator<Item = impl Into<Widget>>) -> Self {
        Self {
            children: Rc::new(crate::util::widgets(children)),
            builder: None,
            item_count: None,
            find_child_index: None,
            viewport_fraction: 1.0,
            fallback_extent: WidgetDefaults::DEFAULT.sliver_fill_viewport_extent,
            pad_ends: true,
            allow_implicit_scrolling: true,
        }
    }

    /// Flutter's `SliverFillViewport(delegate:)`: builds only the pages
    /// needed by layout and preserves retained keys that change index.
    #[must_use]
    pub fn delegate(delegate: impl SliverChildDelegate + 'static) -> Self {
        let delegate: Rc<dyn SliverChildDelegate> = Rc::new(delegate);
        let find_child_index = delegate.can_find_index_by_key().then(|| {
            let delegate = delegate.clone();
            Rc::new(move |key: &WidgetKey| delegate.find_index_by_key(key)) as FindChildIndex
        });
        let (count, builder) = lazy_delegate_builder(delegate);
        let mut sliver =
            Self::from_builder(count.unwrap_or(SliverChildId::MAX_LAZY_SLOTS), builder);
        sliver.item_count = count;
        sliver.find_child_index = find_child_index;
        sliver
    }

    /// Creates a lazy viewport-filling sliver from an indexed child builder.
    #[must_use]
    pub fn builder<W>(item_count: usize, builder: impl Fn(usize) -> W + 'static) -> Self
    where
        W: ScrollItemBuilderResult + 'static,
    {
        Self::from_builder(
            item_count,
            LazyBoxBuilder::from_items(builder).recover_child_errors(false),
        )
    }

    pub(super) fn from_builder(item_count: usize, builder: LazyBoxBuilder) -> Self {
        Self {
            children: Rc::default(),
            builder: Some(builder),
            item_count: Some(item_count),
            find_child_index: None,
            viewport_fraction: 1.0,
            fallback_extent: WidgetDefaults::DEFAULT.sliver_fill_viewport_extent,
            pad_ends: true,
            allow_implicit_scrolling: true,
        }
    }

    pub(super) fn without_child_count(mut self) -> Self {
        if self.builder.is_some() {
            self.item_count = None;
        }
        self
    }

    fn materialization_limit(&self) -> usize {
        self.item_count.unwrap_or_else(|| {
            if self.builder.is_some() {
                SliverChildId::MAX_LAZY_SLOTS
            } else {
                self.children.len()
            }
        })
    }

    pub(super) fn with_child_index_lookup(mut self, callback: Option<FindChildIndex>) -> Self {
        if self.builder.is_some() {
            self.find_child_index = callback;
        }
        self
    }

    #[must_use]
    pub fn viewport_fraction(mut self, fraction: f32) -> Self {
        self.viewport_fraction = fraction.max(0.01);
        self
    }

    /// Sets the extent used when the sliver receives unbounded viewport
    /// constraints. Bounded viewports always derive the page extent from the
    /// viewport itself, matching Flutter's `SliverFillViewport`.
    #[must_use]
    pub fn fallback_extent(mut self, extent: f32) -> Self {
        self.fallback_extent = extent.max(1.0);
        self
    }

    #[must_use]
    pub fn viewport_fraction_value(&self) -> f32 {
        self.viewport_fraction
    }

    /// Returns page index and extent queries for the supplied viewport,
    /// excluding the optional fractional padding around the page sequence.
    #[must_use]
    pub fn extent_metrics(&self, viewport_main_axis_extent: f32) -> FixedExtentSliverMetrics {
        let viewport_extent = fill_viewport_extent(viewport_main_axis_extent, self.fallback_extent);
        FixedExtentSliverMetrics::new(
            self.materialization_limit(),
            f64::from(viewport_extent * self.viewport_fraction),
        )
    }

    /// Expose cached offscreen pages to accessibility when true (default).
    /// When false, only pages overlapping the sliver's visible interval
    /// contribute semantic children; layout and caching are unchanged.
    #[must_use]
    pub fn allow_implicit_scrolling(mut self, allow: bool) -> Self {
        self.allow_implicit_scrolling = allow;
        self
    }

    /// Whether fractional pages are centered at the two ends.
    #[must_use]
    pub const fn pads_ends(&self) -> bool {
        self.pad_ends
    }

    /// Sets Flutter's `padEnds` (default true).
    #[must_use]
    pub fn pad_ends(mut self, pad_ends: bool) -> Self {
        self.pad_ends = pad_ends;
        self
    }
}

impl Sliver for SliverFillViewport {
    fn build(&self, controller: &ScrollController) -> Widget {
        let render = self.create_render_sliver(controller, Axis::Vertical, false);
        single_sliver_viewport(
            controller.clone(),
            Axis::Vertical,
            false,
            ScrollPhysics::default(),
            DEFAULT_SLIVER_CACHE_EXTENT,
            Clip::HardEdge,
            render,
        )
    }

    fn create_render_sliver(
        &self,
        _controller: &ScrollController,
        _axis: Axis,
        _reverse: bool,
    ) -> Box<dyn RenderSliver> {
        let item_count = self.materialization_limit();
        Box::new(ViewportExtentRenderSliver {
            item_count,
            open_end_lower_bound: (self.builder.is_some() && self.item_count.is_none())
                .then_some(0),
            children: (!self.children.is_empty()).then(|| Rc::clone(&self.children)),
            builder: self.builder.clone(),
            find_child_index: self.find_child_index.clone(),
            widgets: FastHashMap::default(),
            viewport_fraction: self.viewport_fraction,
            fallback_extent: self.fallback_extent,
            pad_ends: self.pad_ends,
            allow_implicit_scrolling: self.allow_implicit_scrolling,
        })
    }
}

/// A sliver builder that receives the current sliver constraints during
/// layout, matching Flutter's `SliverLayoutBuilder` contract.
#[derive(Clone)]
pub struct SliverLayoutBuilder {
    builder: SliverLayoutCallback,
}

#[derive(Clone)]
enum SliverLayoutCallback {
    Box(SliverLayoutBuilderFn),
    Sliver {
        builder: NestedSliverLayoutBuilderFn,
        track_dependencies: bool,
    },
}

impl SliverLayoutBuilder {
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new<W>(builder: impl Fn(SliverConstraints) -> W + 'static) -> Self
    where
        W: Into<Widget> + 'static,
    {
        Self {
            builder: SliverLayoutCallback::Box(Rc::new(move |constraints| {
                builder(constraints).into()
            })),
        }
    }

    /// Builds a render sliver at layout time rather than adapting a box.
    /// The result receives the same constraints, and its complete sliver
    /// geometry and child placement become this builder's geometry.
    #[must_use]
    pub fn sliver(builder: impl Fn(SliverConstraints) -> Box<dyn Sliver> + 'static) -> Self {
        Self {
            builder: SliverLayoutCallback::Sliver {
                builder: Rc::new(builder),
                track_dependencies: false,
            },
        }
    }

    /// Builds a render sliver at layout time and observes reactive values
    /// read by the callback. Changes request another layout even when the
    /// scroll constraints and the outer viewport descriptor are unchanged.
    /// Like other tracked builders, the callback must not write signals.
    #[must_use]
    pub fn reactive_sliver(
        builder: impl Fn(SliverConstraints) -> Box<dyn Sliver> + 'static,
    ) -> Self {
        Self {
            builder: SliverLayoutCallback::Sliver {
                builder: Rc::new(builder),
                track_dependencies: true,
            },
        }
    }

    /// Builds the box child at layout time with the ambient widget context.
    /// Inherited values read by the callback invalidate it independently
    /// of changes to the sliver constraints.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn with_context<W>(
        builder: impl for<'a> Fn(&crate::BuildContext<'a>, SliverConstraints) -> W + 'static,
    ) -> Self
    where
        W: Into<Widget> + 'static,
    {
        let builder = Rc::new(builder);
        Self::new(move |constraints| {
            let builder = Rc::clone(&builder);
            // The sliver retains a normal dependency-tracking child
            // builder at this constraint revision.
            crate::Builder::new(move |context| builder(context, constraints).into())
        })
    }
}

impl Sliver for SliverLayoutBuilder {
    fn build(&self, _controller: &ScrollController) -> Widget {
        // The callback belongs to the render-sliver layout phase. Calling it
        // here would fabricate constraints and run application code twice:
        // once while constructing the widget description and again when the
        // viewport has real geometry. This placeholder is replaced by
        // `LayoutBuilderRenderSliver::perform_layout`.
        SizedBox::shrink().into()
    }

    fn create_render_sliver(
        &self,
        controller: &ScrollController,
        axis: Axis,
        reverse: bool,
    ) -> Box<dyn RenderSliver> {
        match &self.builder {
            SliverLayoutCallback::Box(builder) => Box::new(LayoutBuilderRenderSliver {
                builder: Rc::clone(builder),
                child: SizedBox::shrink().into(),
                extent: Cell::new(DEFAULT_LAZY_ITEM_EXTENT),
                last_constraints: None,
                revision: 0,
            }),
            SliverLayoutCallback::Sliver {
                builder,
                track_dependencies,
            } => Box::new(NestedLayoutBuilderRenderSliver::new(
                Rc::clone(builder),
                controller.clone(),
                axis,
                reverse,
                *track_dependencies,
            )),
        }
    }
}

/// Groups multiple slivers along the main axis.
#[derive(TypedBuilder)]
pub struct SliverMainAxisGroup {
    #[builder(
        default,
        setter(transform = |slivers: impl IntoIterator<Item = Box<dyn Sliver>>| {
            slivers.into_iter().collect::<Vec<Box<dyn Sliver>>>()
        })
    )]
    slivers: Vec<Box<dyn Sliver>>,
}

impl Default for SliverMainAxisGroup {
    fn default() -> Self {
        Self::builder().build()
    }
}

impl SliverMainAxisGroup {
    #[must_use]
    pub fn new(slivers: impl IntoIterator<Item = Box<dyn Sliver>>) -> Self {
        Self {
            slivers: slivers.into_iter().collect(),
        }
    }
}

impl Sliver for SliverMainAxisGroup {
    fn build(&self, controller: &ScrollController) -> Widget {
        let built = self
            .slivers
            .iter()
            .map(|s| s.build(controller))
            .collect::<Vec<_>>();
        Column::new(built).into()
    }

    fn create_render_sliver(
        &self,
        controller: &ScrollController,
        axis: Axis,
        reverse: bool,
    ) -> Box<dyn RenderSliver> {
        Box::new(SequenceRenderSliver::main_axis_group(
            self.slivers
                .iter()
                .map(|sliver| sliver.create_render_sliver(controller, axis, reverse))
                .collect(),
        ))
    }
}

/// Groups multiple slivers across the cross axis.
#[derive(TypedBuilder)]
pub struct SliverCrossAxisGroup {
    #[builder(
        default,
        setter(transform = |slivers: impl IntoIterator<Item = Box<dyn Sliver>>| {
            slivers.into_iter().collect::<Vec<Box<dyn Sliver>>>()
        })
    )]
    slivers: Vec<Box<dyn Sliver>>,
}

impl Default for SliverCrossAxisGroup {
    fn default() -> Self {
        Self::builder().build()
    }
}

impl SliverCrossAxisGroup {
    #[must_use]
    pub fn new(slivers: impl IntoIterator<Item = Box<dyn Sliver>>) -> Self {
        Self {
            slivers: slivers.into_iter().collect(),
        }
    }
}

impl Sliver for SliverCrossAxisGroup {
    fn build(&self, controller: &ScrollController) -> Widget {
        let built = self
            .slivers
            .iter()
            .map(|s| s.build(controller))
            .collect::<Vec<_>>();
        Row::new(built).into()
    }

    fn create_render_sliver(
        &self,
        controller: &ScrollController,
        axis: Axis,
        reverse: bool,
    ) -> Box<dyn RenderSliver> {
        Box::new(CrossAxisGroupRenderSliver::new(
            self.slivers
                .iter()
                .map(|sliver| {
                    (
                        sliver.create_cross_axis_group_child(controller, axis, reverse),
                        sliver.cross_axis_flex().unwrap_or(1),
                    )
                })
                .collect(),
        ))
    }
}

/// Lays out several slivers against the same main-axis scroll position while
/// dividing the cross axis into flex lanes. Each lane has independent sliver
/// geometry, but the group consumes the maximum lane scroll extent.
pub(super) struct CrossAxisGroupRenderSliver {
    children: Vec<(Box<dyn RenderSliver>, usize)>,
    #[cfg(debug_assertions)]
    reported_exhaustion: bool,
}

impl CrossAxisGroupRenderSliver {
    fn new(children: Vec<(Box<dyn RenderSliver>, usize)>) -> Self {
        Self {
            children,
            #[cfg(debug_assertions)]
            reported_exhaustion: false,
        }
    }

    #[cfg(debug_assertions)]
    fn exhausted_layout(&mut self) -> SliverLayout {
        if !std::mem::replace(&mut self.reported_exhaustion, true) {
            let details = incular_core::FlutterErrorDetails::new(
                "SliverCrossAxisGroup ran out of extent before child could be laid out.",
            )
            .library("rendering library")
            .context(incular_core::ErrorDescription::new(
                "while laying out a SliverCrossAxisGroup. Constrained lanes are laid out first. Leave positive cross-axis extent for every remaining lane.",
            ));
            incular_core::FlutterError::report_error(&details);
        }
        SliverLayout::empty(SliverGeometry::ZERO)
    }

    pub(super) fn adopt_compatible_state(
        &mut self,
        previous: &mut Self,
        probes: &mut u64,
        preserve_anchor: bool,
    ) {
        for ((fresh, _), (retained, _)) in self.children.iter_mut().zip(&mut previous.children) {
            super::layout::transfer_retained_sliver_state(
                &mut **fresh,
                &mut **retained,
                probes,
                preserve_anchor,
            );
        }
    }
}

impl RenderSliver for CrossAxisGroupRenderSliver {
    fn visit_item_slivers(
        &self,
        place: super::ItemSliverPlace,
        visit: &mut dyn FnMut(&Rc<super::ItemSliver>, super::ItemSliverPlace),
    ) {
        for (lane, (sliver, _)) in self.children.iter().enumerate() {
            sliver.visit_item_slivers(place.scoped(lane), visit);
        }
    }

    fn packed_grids(&self, out: &mut Vec<super::PackedGridReport>) {
        for (lane, (sliver, _)) in self.children.iter().enumerate() {
            super::geometry::append_scoped_packed_grids(&**sliver, lane, out);
        }
    }

    fn has_open_trailing_extent(&self) -> bool {
        // Parallel lanes contribute a maximum; one unresolved lane
        // prevents that maximum from being known.
        self.children
            .iter()
            .any(|(sliver, _)| sliver.has_open_trailing_extent())
    }

    fn append_padding_hit_path(
        &self,
        child: SliverChildId,
        path: &mut Vec<super::SliverPaddingExtents>,
    ) {
        if let Some((sliver, _)) = self.children.get(child.scope()) {
            sliver.append_padding_hit_path(child.local(), path);
        }
    }

    fn reveal_child(
        &mut self,
        child: SliverChildId,
        rect: Rect,
        options: &ShowOnScreen,
    ) -> Option<Rect> {
        let (sliver, _) = self.children.get_mut(child.scope())?;
        sliver.reveal_child(child.local(), rect, options)
    }

    fn set_child_focus_keep_alive(
        &mut self,
        child: SliverChildId,
        grid_tile: Option<usize>,
        keep_alive: bool,
    ) -> bool {
        self.update_child_retention(
            child,
            grid_tile,
            super::SliverKeepAliveSource::Focus,
            keep_alive,
        )
    }

    fn update_child_retention(
        &mut self,
        child: SliverChildId,
        grid_tile: Option<usize>,
        source: super::SliverKeepAliveSource,
        keep_alive: bool,
    ) -> bool {
        // The viewport addresses a flattened row. Strip this lane's scope
        // and forward the same retention source to its actual materializer.
        self.children
            .get_mut(child.scope())
            .is_some_and(|(sliver, _)| {
                sliver.update_child_retention(child.local(), grid_tile, source, keep_alive)
            })
    }

    fn scroll_layout_dependency(&self) -> SliverScrollDependency {
        self.children
            .iter()
            .map(|(child, _)| child.scroll_layout_dependency())
            .max()
            .unwrap_or(SliverScrollDependency::CacheWindow)
    }

    fn perform_layout(&mut self, constraints: SliverConstraints) -> SliverLayout {
        // Flutter lays out fixed lanes first, subtracting the width that
        // each actually reports. Only remaining space is divided by flex.
        let mut fixed = Vec::new();
        let mut total_flex = 0usize;
        let mut remaining = constraints.cross_axis_extent;
        for (sliver, flex) in &mut self.children {
            if *flex != 0 {
                total_flex = total_flex.saturating_add(*flex);
                continue;
            }
            // A genuinely zero-size host is allowed. A positive viewport
            // exhausted by earlier fixed lanes is a declaration error.
            #[cfg(debug_assertions)]
            if constraints.cross_axis_extent > 0. && remaining <= 0. {
                return self.exhausted_layout();
            }
            let layout = sliver.perform_layout(SliverConstraints {
                cross_axis_extent: remaining,
                ..constraints
            });
            let reported = sliver.reported_cross_axis_extent();
            debug_assert!(
                reported.is_some(),
                "a zero-flex sliver must report its cross extent"
            );
            let extent = reported.unwrap_or(remaining).clamp(0., remaining);
            remaining -= extent;
            fixed.push((layout, extent));
        }
        let extent_per_flex = remaining / total_flex.max(1) as f32;
        #[cfg(debug_assertions)]
        {
            if total_flex != 0 && constraints.cross_axis_extent > 0. && extent_per_flex <= 0. {
                return self.exhausted_layout();
            }
            self.reported_exhaustion = false;
        }
        let mut fixed = fixed.into_iter();
        let mut cross_offset = 0.;
        let mut geometry = SliverGeometry::ZERO;
        let mut absorbed_overlap = 0.;
        let mut lanes = Vec::with_capacity(self.children.len());
        for (lane, (sliver, flex)) in self.children.iter_mut().enumerate() {
            let (layout, lane_extent) = if *flex == 0 {
                fixed.next().expect("every fixed lane was already laid out")
            } else {
                let extent = extent_per_flex * *flex as f32;
                let layout = sliver.perform_layout(SliverConstraints {
                    cross_axis_extent: extent,
                    ..constraints
                });
                let reported = sliver.reported_cross_axis_extent().unwrap_or(extent);
                (layout, reported.clamp(0., extent))
            };
            let lane_geometry = layout.geometry.normalized();
            if lane_geometry.scroll_offset_correction.is_some() {
                return SliverLayout::empty(lane_geometry);
            }
            if lane_geometry.scroll_extent > geometry.scroll_extent {
                geometry = lane_geometry;
                absorbed_overlap = layout.absorbed_overlap;
            }
            lanes.push((lane, cross_offset, lane_geometry, layout.children));
            cross_offset += lane_extent;
        }

        // Pin independently in each lane, then push its paint back inside
        // the group's trailing edge. A viewport-wide pin stack would make
        // neighboring lanes obstruct each other or pin over the next sliver.
        let remaining_main = geometry.scroll_extent - constraints.scroll_offset;
        let reverse =
            constraints.reverse ^ (constraints.growth_direction == SliverGrowthDirection::Reverse);
        let mut children = Vec::with_capacity(lanes.iter().map(|lane| lane.3.len()).sum());
        for (lane, cross, lane_geometry, placements) in lanes {
            let correction = (lane_geometry.paint_extent - remaining_main).max(0.);
            // Flutter sets the lane's physical paint offset even when the
            // main axis runs backwards. Translate from the group's physical
            // paint origin into the viewport's logical scroll coordinates.
            let main_adjustment = if reverse {
                geometry.paint_extent - lane_geometry.paint_extent + correction
            } else {
                -correction
            };
            for mut child in placements {
                child.id = SliverChildId::scoped(lane, child.id);
                child.cross_offset += cross;
                if child.placement == SliverChildPlacement::Pinned {
                    child.offset = child.offset.max(f64::from(constraints.scroll_offset));
                    child.placement = SliverChildPlacement::Floating;
                }
                child.offset += f64::from(main_adjustment);
                children.push(child);
            }
        }
        SliverLayout {
            geometry,
            children,
            absorbed_overlap,
        }
    }

    fn set_child_extent(&mut self, child: SliverChildId, extent: f32) -> bool {
        let lane = child.scope();
        self.children
            .get_mut(lane)
            .is_some_and(|(sliver, _)| sliver.set_child_extent(child.local(), extent))
    }

    fn revision(&self) -> u64 {
        self.children
            .iter()
            .map(|(sliver, _)| sliver.revision())
            .fold(0, u64::wrapping_add)
    }

    fn tick(&mut self, now: Instant) -> bool {
        // Each lane advances independently in the same frame.
        self.children
            .iter_mut()
            .fold(false, |changed, (sliver, _)| sliver.tick(now) | changed)
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }

    fn is_animating(&self) -> bool {
        self.children
            .iter()
            .any(|(sliver, _)| sliver.is_animating())
    }

    fn set_reduced_motion(&mut self, reduced: bool) {
        for (sliver, _) in &mut self.children {
            sliver.set_reduced_motion(reduced);
        }
    }
}

fn checked_cross_axis_flex(flex: usize) -> usize {
    debug_assert!(
        flex > 0,
        "SliverCrossAxisExpanded flex must be greater than zero"
    );
    flex.max(1)
}

/// Expands a sliver across cross-axis group space.
#[derive(TypedBuilder)]
pub struct SliverCrossAxisExpanded {
    #[builder(default = 1, setter(transform = |flex: usize| checked_cross_axis_flex(flex)))]
    flex: usize,
    #[builder(setter(transform = |sliver: impl Sliver + 'static| {
        Box::new(sliver) as Box<dyn Sliver>
    }))]
    sliver: Box<dyn Sliver>,
}

impl SliverCrossAxisExpanded {
    #[must_use]
    pub fn new(flex: usize, sliver: impl Sliver + 'static) -> Self {
        Self {
            flex: checked_cross_axis_flex(flex),
            sliver: Box::new(sliver),
        }
    }
}

impl Sliver for SliverCrossAxisExpanded {
    fn build(&self, controller: &ScrollController) -> Widget {
        crate::layout::Expanded::new(self.sliver.build(controller))
            .flex(self.flex as u32)
            .into()
    }

    fn create_render_sliver(
        &self,
        controller: &ScrollController,
        axis: Axis,
        reverse: bool,
    ) -> Box<dyn RenderSliver> {
        #[cfg(debug_assertions)]
        incular_core::FlutterError::report_error(
            &incular_core::FlutterErrorDetails::new(
                "SliverCrossAxisExpanded requires renderObject.parent is RenderSliverCrossAxisGroup.",
            )
            .library("widgets library")
            .context(incular_core::ErrorDescription::new(
                "while applying sliver parent data. Place SliverCrossAxisExpanded directly inside a SliverCrossAxisGroup.",
            )),
        );
        self.sliver.create_render_sliver(controller, axis, reverse)
    }

    fn create_cross_axis_group_child(
        &self,
        controller: &ScrollController,
        axis: Axis,
        reverse: bool,
    ) -> Box<dyn RenderSliver> {
        self.sliver.create_render_sliver(controller, axis, reverse)
    }

    fn cross_axis_flex(&self) -> Option<usize> {
        Some(self.flex)
    }
}

/// Constrains the cross-axis dimension of a sliver.
#[derive(TypedBuilder)]
pub struct SliverConstrainedCrossAxis {
    max_extent: f32,
    #[builder(setter(transform = |sliver: impl Sliver + 'static| {
        Box::new(sliver) as Box<dyn Sliver>
    }))]
    sliver: Box<dyn Sliver>,
}

impl SliverConstrainedCrossAxis {
    #[must_use]
    pub fn new(max_extent: f32, sliver: impl Sliver + 'static) -> Self {
        Self {
            max_extent,
            sliver: Box::new(sliver),
        }
    }

    fn resolved_max_extent(&self) -> f32 {
        #[cfg(debug_assertions)]
        if self.max_extent < 0.0 || self.max_extent.is_nan() {
            incular_core::FlutterError::report_error(
                &incular_core::FlutterErrorDetails::new(
                    "SliverConstrainedCrossAxis maxExtent must be nonnegative.",
                )
                .library("widgets library")
                .context(incular_core::ErrorDescription::new(
                    "while creating sliver cross-axis constraints",
                )),
            );
        }
        self.max_extent.max(0.0)
    }
}

impl Sliver for SliverConstrainedCrossAxis {
    fn build(&self, controller: &ScrollController) -> Widget {
        self.build_with_config(controller, Axis::Vertical, false)
    }

    fn build_with_config(
        &self,
        controller: &ScrollController,
        axis: Axis,
        reverse: bool,
    ) -> Widget {
        let max_extent = self.resolved_max_extent();
        let bounds = if axis.is_vertical() {
            Size::new(max_extent, f32::INFINITY)
        } else {
            Size::new(f32::INFINITY, max_extent)
        };
        crate::layout::ConstrainedBox::new(
            Constraints::loose(bounds),
            self.sliver.build_with_config(controller, axis, reverse),
        )
        .into()
    }

    fn cross_axis_flex(&self) -> Option<usize> {
        Some(0)
    }

    fn create_render_sliver(
        &self,
        controller: &ScrollController,
        axis: Axis,
        reverse: bool,
    ) -> Box<dyn RenderSliver> {
        let max_extent = self.resolved_max_extent();
        Box::new(super::layout::ConstrainedCrossAxisRenderSliver::new(
            self.sliver.create_render_sliver(controller, axis, reverse),
            max_extent,
        ))
    }
}

/// Paints one decoration behind or in front of an entire sliver.
#[derive(TypedBuilder)]
pub struct DecoratedSliver {
    #[builder(default)]
    decoration: incular_rendering::Decoration,
    #[builder(default, setter(strip_option))]
    box_decoration: Option<crate::BoxDecoration>,
    #[builder(default, setter(strip_option))]
    painter_factory: Option<SliverBoxPainterFactory>,
    #[builder(default)]
    position: crate::DecorationPosition,
    #[builder(setter(transform = |sliver: impl Sliver + 'static| {
        Box::new(sliver) as Box<dyn Sliver>
    }))]
    sliver: Box<dyn Sliver>,
}

impl DecoratedSliver {
    #[must_use]
    pub fn new(decoration: incular_rendering::Decoration, sliver: impl Sliver + 'static) -> Self {
        Self {
            decoration,
            box_decoration: None,
            painter_factory: None,
            position: crate::DecorationPosition::Background,
            sliver: Box::new(sliver),
        }
    }

    /// Uses the same BoxDecoration painter as a mounted DecoratedBox.
    #[must_use]
    pub fn new_box(decoration: crate::BoxDecoration, sliver: impl Sliver + 'static) -> Self {
        Self {
            box_decoration: Some(decoration),
            ..Self::new(incular_rendering::Decoration::default(), sliver)
        }
    }

    /// Uses a custom box painter retained by the viewport's render sliver.
    #[must_use]
    pub fn new_with_painter(
        factory: SliverBoxPainterFactory,
        sliver: impl Sliver + 'static,
    ) -> Self {
        Self {
            painter_factory: Some(factory),
            ..Self::new(incular_rendering::Decoration::default(), sliver)
        }
    }

    #[must_use]
    pub fn position(mut self, position: crate::DecorationPosition) -> Self {
        self.position = position;
        self
    }

    /// The rendering data from the low-level constructor.
    #[must_use]
    pub fn decoration(&self) -> &incular_rendering::Decoration {
        &self.decoration
    }

    #[must_use]
    pub fn box_decoration(&self) -> Option<&crate::BoxDecoration> {
        self.box_decoration.as_ref()
    }

    fn decorator(&self) -> Rc<dyn Fn(Widget) -> Widget> {
        if let Some(decoration) = &self.box_decoration {
            let decoration = decoration.clone();
            let position = self.position;
            return Rc::new(move |child| {
                crate::painting_effects::decorated(decoration.clone(), position, child)
            });
        }
        let decoration = self.decoration.clone();
        Rc::new(move |child| {
            Widget::decorated(
                None,
                decoration.background.clone(),
                decoration.border,
                decoration.border_radius,
                child,
            )
        })
    }
}

impl Sliver for DecoratedSliver {
    fn build(&self, controller: &ScrollController) -> Widget {
        let child = self.sliver.build(controller);
        let decorate = self.decorator();
        if self.box_decoration.is_none() && self.position == crate::DecorationPosition::Foreground {
            let decoration = crate::IgnorePointer::new(crate::ExcludeSemantics::new(decorate(
                crate::SizedBox::shrink().into(),
            )));
            crate::Stack::new([child, crate::Positioned::fill(decoration).into()]).into()
        } else {
            decorate(child)
        }
    }

    fn create_render_sliver(
        &self,
        controller: &ScrollController,
        axis: Axis,
        reverse: bool,
    ) -> Box<dyn RenderSliver> {
        let inner = self.sliver.create_render_sliver(controller, axis, reverse);
        Box::new(super::sliver_decoration::DecoratedRenderSliver::new(
            inner,
            self.decorator(),
            self.position,
            self.painter_factory.clone(),
        ))
    }
}

/// Sliver opacity wrapper.
#[derive(TypedBuilder)]
pub struct SliverOpacity {
    #[builder(setter(transform = |opacity: f32| opacity.clamp(0.0, 1.0)))]
    opacity: f32,
    #[builder(setter(transform = |sliver: impl Sliver + 'static| {
        Box::new(sliver) as Box<dyn Sliver>
    }))]
    sliver: Box<dyn Sliver>,
    #[builder(default)]
    always_include_semantics: bool,
}

impl SliverOpacity {
    #[must_use]
    pub fn new(opacity: f32, sliver: impl Sliver + 'static) -> Self {
        Self {
            opacity: opacity.clamp(0.0, 1.0),
            sliver: Box::new(sliver),
            always_include_semantics: false,
        }
    }

    /// Flutter's `alwaysIncludeSemantics`: keep the sliver's semantics while
    /// the opacity is zero.
    #[must_use]
    pub fn always_include_semantics(mut self, include: bool) -> Self {
        self.always_include_semantics = include;
        self
    }
}

impl Sliver for SliverOpacity {
    fn build(&self, controller: &ScrollController) -> Widget {
        crate::Opacity::new(self.opacity, self.sliver.build(controller))
            .always_include_semantics(self.always_include_semantics)
            .into()
    }

    fn create_render_sliver(
        &self,
        controller: &ScrollController,
        axis: Axis,
        reverse: bool,
    ) -> Box<dyn RenderSliver> {
        Box::new(super::sliver_layer::OpacityRenderSliver::new(
            self.sliver.create_render_sliver(controller, axis, reverse),
            self.opacity,
            self.always_include_semantics,
        ))
    }
}

/// Sliver offstage wrapper.
#[derive(TypedBuilder)]
pub struct SliverOffstage {
    offstage: bool,
    #[builder(setter(transform = |sliver: impl Sliver + 'static| {
        Box::new(sliver) as Box<dyn Sliver>
    }))]
    sliver: Box<dyn Sliver>,
}

impl SliverOffstage {
    #[must_use]
    pub fn new(offstage: bool, sliver: impl Sliver + 'static) -> Self {
        Self {
            offstage,
            sliver: Box::new(sliver),
        }
    }
}

impl Sliver for SliverOffstage {
    fn build(&self, controller: &ScrollController) -> Widget {
        crate::layout::Offstage::new(self.sliver.build(controller))
            .offstage(self.offstage)
            .into()
    }

    fn create_render_sliver(
        &self,
        controller: &ScrollController,
        axis: Axis,
        reverse: bool,
    ) -> Box<dyn RenderSliver> {
        let offstage = self.offstage;
        let inner = self.sliver.create_render_sliver(controller, axis, reverse);
        Box::new(WidgetWrapRenderSliver {
            inner: RefCell::new(inner),
            hidden: offstage,
            wrap: Rc::new(move |widget| {
                crate::layout::Offstage::new(widget)
                    .offstage(offstage)
                    .into()
            }),
        })
    }
}

/// Sliver ignore pointer wrapper.
#[derive(TypedBuilder)]
pub struct SliverIgnorePointer {
    ignoring: bool,
    #[builder(setter(transform = |sliver: impl Sliver + 'static| {
        Box::new(sliver) as Box<dyn Sliver>
    }))]
    sliver: Box<dyn Sliver>,
}

impl SliverIgnorePointer {
    #[must_use]
    pub fn new(ignoring: bool, sliver: impl Sliver + 'static) -> Self {
        Self {
            ignoring,
            sliver: Box::new(sliver),
        }
    }
}

impl Sliver for SliverIgnorePointer {
    fn build(&self, controller: &ScrollController) -> Widget {
        crate::IgnorePointer::new(self.sliver.build(controller))
            .ignoring(self.ignoring)
            .into()
    }

    fn create_render_sliver(
        &self,
        controller: &ScrollController,
        axis: Axis,
        reverse: bool,
    ) -> Box<dyn RenderSliver> {
        let ignoring = self.ignoring;
        let inner = self.sliver.create_render_sliver(controller, axis, reverse);
        Box::new(WidgetWrapRenderSliver {
            inner: RefCell::new(inner),
            hidden: false,
            wrap: Rc::new(move |widget| {
                crate::IgnorePointer::new(widget).ignoring(ignoring).into()
            }),
        })
    }
}

/// A sliver that avoids the selected inherited safe-area insets.
#[derive(TypedBuilder)]
pub struct SliverSafeArea {
    #[builder(default = incular_config::MediaQueryEdges::ALL)]
    edges: incular_config::MediaQueryEdges,
    #[builder(default = EdgeInsets::ZERO)]
    minimum: EdgeInsets,
    #[builder(default, setter(skip))]
    preserve_view_padding: bool,
    #[builder(setter(transform = |sliver: impl Sliver + 'static| {
        Box::new(sliver) as Box<dyn Sliver>
    }))]
    sliver: Box<dyn Sliver>,
}

impl SliverSafeArea {
    #[must_use]
    pub fn new(sliver: impl Sliver + 'static) -> Self {
        Self {
            edges: incular_config::MediaQueryEdges::ALL,
            minimum: EdgeInsets::ZERO,
            preserve_view_padding: false,
            sliver: Box::new(sliver),
        }
    }

    /// Applies only main-axis MediaQuery padding for an animated scroll view.
    pub(crate) fn media_main_axis(sliver: impl Sliver + 'static, axis: Axis) -> Self {
        let mut area = match axis {
            Axis::Horizontal => Self::new(sliver).top(false).bottom(false),
            Axis::Vertical => Self::new(sliver).left(false).right(false),
        };
        area.preserve_view_padding = true;
        area
    }

    #[must_use]
    pub fn left(mut self, enabled: bool) -> Self {
        self.edges.left = enabled;
        self
    }

    #[must_use]
    pub fn top(mut self, enabled: bool) -> Self {
        self.edges.top = enabled;
        self
    }

    #[must_use]
    pub fn right(mut self, enabled: bool) -> Self {
        self.edges.right = enabled;
        self
    }

    #[must_use]
    pub fn bottom(mut self, enabled: bool) -> Self {
        self.edges.bottom = enabled;
        self
    }

    /// Reports which ambient padding edges the sliver avoids.
    #[must_use]
    pub fn diagnostics(&self) -> incular_core::DiagnosticsNode {
        crate::safe_area::safe_area_diagnostics("SliverSafeArea", self.edges)
    }

    #[must_use]
    pub fn minimum(mut self, minimum: EdgeInsets) -> Self {
        self.minimum = minimum;
        self
    }
}

impl Sliver for SliverSafeArea {
    fn build(&self, controller: &ScrollController) -> Widget {
        self.build_with_config(controller, Axis::Vertical, false)
    }

    fn build_with_config(
        &self,
        controller: &ScrollController,
        axis: Axis,
        reverse: bool,
    ) -> Widget {
        let child = self.sliver.build_with_config(controller, axis, reverse);
        if self.preserve_view_padding {
            let edges = self.edges;
            let child = crate::MediaQuery::remove_only_padding(child, edges);
            return crate::Builder::new(move |context| {
                let data = context.media_query_padding().unwrap_or_default();
                let padding = EdgeInsets::only(
                    if edges.left { data.left } else { 0. },
                    if edges.top { data.top } else { 0. },
                    if edges.right { data.right } else { 0. },
                    if edges.bottom { data.bottom } else { 0. },
                );
                Padding::new(padding, child.clone()).into()
            })
            .into();
        }
        crate::SafeArea::new(child)
            .sides(
                self.edges.left,
                self.edges.top,
                self.edges.right,
                self.edges.bottom,
            )
            .minimum(self.minimum)
            .into()
    }

    fn create_render_sliver(
        &self,
        controller: &ScrollController,
        axis: Axis,
        reverse: bool,
    ) -> Box<dyn RenderSliver> {
        let inner = self.sliver.create_render_sliver(controller, axis, reverse);
        Box::new(PaddingRenderSliver {
            inner: RefCell::new(inner),
            padding: crate::EdgeInsetsGeometry::Physical(EdgeInsets::ZERO),
            safe_padding: Some(SliverSafePadding {
                minimum: self.minimum,
                edges: self.edges,
                preserve_view_padding: self.preserve_view_padding,
                geometry_only: false,
            }),
            resolved_main_axis: None,
            #[cfg(debug_assertions)]
            debug_padding: None,
        })
    }
}

/// Sliver visibility wrapper (Flutter `SliverVisibility`).
///
/// A hidden sliver is replaced by `replacement_sliver` (an empty sliver by
/// default) unless it maintains its state. With `maintain_size` it keeps its
/// scroll extent, so following slivers do not move; without it, it takes no
/// extent. The flags follow Flutter's dependencies: size needs animation,
/// animation needs state, and interactivity and semantics need size.
///
/// # Panics
///
/// [`Sliver::build`] and [`Sliver::create_render_sliver`] panic when the
/// flags violate those dependencies. Use [`SliverVisibility::try_build`] and
/// [`SliverVisibility::try_create_render_sliver`] to handle that case.
#[derive(TypedBuilder)]
pub struct SliverVisibility {
    visible: bool,
    #[builder(setter(transform = |sliver: impl Sliver + 'static| {
        Box::new(sliver) as Box<dyn Sliver>
    }))]
    sliver: Box<dyn Sliver>,
    #[builder(default, setter(skip))]
    replacement_sliver: Option<Box<dyn Sliver>>,
    #[builder(default)]
    maintain_state: bool,
    #[builder(default)]
    maintain_animation: bool,
    #[builder(default)]
    maintain_size: bool,
    #[builder(default)]
    maintain_semantics: bool,
    #[builder(default)]
    maintain_interactivity: bool,
}

impl SliverVisibility {
    #[must_use]
    pub fn new(visible: bool, sliver: impl Sliver + 'static) -> Self {
        Self {
            visible,
            sliver: Box::new(sliver),
            replacement_sliver: None,
            maintain_state: false,
            maintain_animation: false,
            maintain_size: false,
            maintain_semantics: false,
            maintain_interactivity: false,
        }
    }

    /// Flutter `SliverVisibility.maintain`: keeps state, animation, size,
    /// semantics and interactivity while hidden.
    #[must_use]
    pub fn maintain(visible: bool, sliver: impl Sliver + 'static) -> Self {
        Self {
            maintain_state: true,
            maintain_animation: true,
            maintain_size: true,
            maintain_semantics: true,
            maintain_interactivity: true,
            ..Self::new(visible, sliver)
        }
    }

    /// Flutter `replacementSliver`: shown while hidden without maintained
    /// state. Ignored when state is maintained.
    #[must_use]
    pub fn replacement_sliver(mut self, sliver: impl Sliver + 'static) -> Self {
        self.replacement_sliver = Some(Box::new(sliver));
        self
    }

    #[must_use]
    pub fn maintain_state(mut self, maintain: bool) -> Self {
        self.maintain_state = maintain;
        self
    }

    #[must_use]
    pub fn maintain_animation(mut self, maintain: bool) -> Self {
        self.maintain_animation = maintain;
        self
    }

    #[must_use]
    pub fn maintain_size(mut self, maintain: bool) -> Self {
        self.maintain_size = maintain;
        self
    }

    #[must_use]
    pub fn maintain_semantics(mut self, maintain: bool) -> Self {
        self.maintain_semantics = maintain;
        self
    }

    #[must_use]
    pub fn maintain_interactivity(mut self, maintain: bool) -> Self {
        self.maintain_interactivity = maintain;
        self
    }

    /// Flutter's constructor assertions, checked when the sliver is built.
    fn check_flags(&self) -> Result<(), SliverVisibilityFlagError> {
        if self.maintain_interactivity && !self.maintain_size {
            return Err(SliverVisibilityFlagError::InteractivityNeedsSize);
        }
        if self.maintain_semantics && !self.maintain_size {
            return Err(SliverVisibilityFlagError::SemanticsNeedsSize);
        }
        if self.maintain_size && !self.maintain_animation {
            return Err(SliverVisibilityFlagError::SizeNeedsAnimation);
        }
        if self.maintain_animation && !self.maintain_state {
            return Err(SliverVisibilityFlagError::AnimationNeedsState);
        }
        Ok(())
    }

    /// Builds the sliver's widget, or reports an inconsistent flag
    /// combination.
    ///
    /// # Errors
    ///
    /// Returns a [`SliverVisibilityFlagError`] when a `maintain_*` flag is
    /// set without the flag it depends on.
    pub fn try_build(
        &self,
        controller: &ScrollController,
    ) -> Result<Widget, SliverVisibilityFlagError> {
        self.check_flags()?;
        if !self.maintain_state {
            return Ok(if self.visible {
                self.sliver.build(controller)
            } else if let Some(replacement) = &self.replacement_sliver {
                replacement.build(controller)
            } else {
                SizedBox::shrink().into()
            });
        }
        Ok(wrap_visibility(self.flags(), self.sliver.build(controller)))
    }

    /// Creates the retained render sliver, or reports an inconsistent flag
    /// combination.
    ///
    /// # Errors
    ///
    /// Returns a [`SliverVisibilityFlagError`] when a `maintain_*` flag is
    /// set without the flag it depends on.
    pub fn try_create_render_sliver(
        &self,
        controller: &ScrollController,
        axis: Axis,
        reverse: bool,
    ) -> Result<Box<dyn RenderSliver>, SliverVisibilityFlagError> {
        self.check_flags()?;
        if !self.maintain_state {
            return Ok(if self.visible {
                self.sliver.create_render_sliver(controller, axis, reverse)
            } else if let Some(replacement) = &self.replacement_sliver {
                replacement.create_render_sliver(controller, axis, reverse)
            } else {
                // Nothing retained: do not lay out or run the concealed
                // sliver's lazy builder merely to replace its children.
                Box::new(EmptyRenderSliver)
            });
        }
        let inner = self.sliver.create_render_sliver(controller, axis, reverse);
        Ok(Box::new(WidgetWrapRenderSliver {
            inner: RefCell::new(inner),
            // A maintained size keeps the sliver's geometry; its children
            // are hidden by the box `Visibility` wrap.
            hidden: !self.visible && !self.maintain_size,
            wrap: {
                let flags = self.flags();
                Rc::new(move |widget| wrap_visibility(flags, widget))
            },
        }))
    }

    fn flags(&self) -> VisibilityFlags {
        VisibilityFlags {
            visible: self.visible,
            state: self.maintain_state,
            animation: self.maintain_animation,
            size: self.maintain_size,
            semantics: self.maintain_semantics,
            interactivity: self.maintain_interactivity,
        }
    }
}

/// The six `SliverVisibility` flags, copied into the wrap closure.
#[derive(Clone, Copy)]
struct VisibilityFlags {
    visible: bool,
    state: bool,
    animation: bool,
    size: bool,
    semantics: bool,
    interactivity: bool,
}

fn wrap_visibility(flags: VisibilityFlags, widget: Widget) -> Widget {
    crate::layout::Visibility::new(widget)
        .visible(flags.visible)
        .maintain_state(flags.state)
        .maintain_animation(flags.animation)
        .maintain_size(flags.size)
        .maintain_semantics(flags.semantics)
        .maintain_interactivity(flags.interactivity)
        .maintain_focusability(flags.state)
        .into_sliver_widget()
}

impl Sliver for SliverVisibility {
    /// # Panics
    ///
    /// Panics when the `maintain_*` flags are inconsistent. Use
    /// [`SliverVisibility::try_build`] to handle that case.
    fn build(&self, controller: &ScrollController) -> Widget {
        self.try_build(controller)
            .expect("SliverVisibility flags must be consistent; use try_build")
    }

    /// # Panics
    ///
    /// Panics when the `maintain_*` flags are inconsistent. Use
    /// [`SliverVisibility::try_create_render_sliver`] to handle that case.
    fn create_render_sliver(
        &self,
        controller: &ScrollController,
        axis: Axis,
        reverse: bool,
    ) -> Box<dyn RenderSliver> {
        self.try_create_render_sliver(controller, axis, reverse)
            .expect("SliverVisibility flags must be consistent; use try_create_render_sliver")
    }
}

/// Which [`SliverVisibility`] `maintain_*` flag lacks the flag it depends on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SliverVisibilityFlagError {
    /// `maintain_interactivity` requires `maintain_size`.
    InteractivityNeedsSize,
    /// `maintain_semantics` requires `maintain_size`.
    SemanticsNeedsSize,
    /// `maintain_size` requires `maintain_animation`.
    SizeNeedsAnimation,
    /// `maintain_animation` requires `maintain_state`.
    AnimationNeedsState,
}

impl std::fmt::Display for SliverVisibilityFlagError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::InteractivityNeedsSize => {
                "SliverVisibility: maintain_interactivity requires maintain_size"
            }
            Self::SemanticsNeedsSize => {
                "SliverVisibility: maintain_semantics requires maintain_size"
            }
            Self::SizeNeedsAnimation => {
                "SliverVisibility: maintain_size requires maintain_animation"
            }
            Self::AnimationNeedsState => {
                "SliverVisibility: maintain_animation requires maintain_state"
            }
        })
    }
}

impl std::error::Error for SliverVisibilityFlagError {}

/// Pinned leading header sliver.
#[derive(TypedBuilder)]
pub struct PinnedHeaderSliver {
    #[builder(setter(into))]
    child: Widget,
}

impl PinnedHeaderSliver {
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            child: child.into(),
        }
    }
}

impl Sliver for PinnedHeaderSliver {
    fn build(&self, controller: &ScrollController) -> Widget {
        self.build_with_config(controller, Axis::Vertical, false)
    }

    fn build_with_config(
        &self,
        controller: &ScrollController,
        axis: Axis,
        reverse: bool,
    ) -> Widget {
        // Flutter's PinnedHeaderSliver derives its extent from the child's
        // laid-out size.  Do not impose the old arbitrary 48px extent here.
        Widget::persistent_header_with_config(
            controller.clone(),
            self.child.clone(),
            axis,
            reverse,
            true,
        )
    }

    fn create_render_sliver(
        &self,
        _controller: &ScrollController,
        _axis: Axis,
        _reverse: bool,
    ) -> Box<dyn RenderSliver> {
        Box::new(BoxRenderSliver::pinned(self.child.clone()))
    }
}

/// Flutter's `FloatingHeaderSnapMode`: how a snapping header lays out while
/// it expands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FloatingHeaderSnapMode {
    /// The header expands over the scrollable content (Flutter default).
    #[default]
    Overlay,
    /// The header expands and the content keeps scrolling out of the way.
    Scroll,
}

/// Floating header sliver.
///
/// Snapping is on by default, as in Flutter: when a scroll activity ends with
/// the header partially revealed, scroll-activity ends animate it to the revealed
/// or hidden edge according to the last user scroll direction, using
/// the direction's timing (300 ms, ease-in-out by default). Snapping changes presentation: the
/// logical scroll extent and controller offset never move. A new scroll
/// activity interrupts from the current presentation even before the offset
/// moves, and an end stranded inside that newer activity never starts a run.
/// Under reduced motion the endpoint resolves immediately without animating.
#[derive(TypedBuilder)]
pub struct SliverFloatingHeader {
    #[builder(setter(into))]
    child: Widget,
    #[builder(default = true)]
    snap: bool,
    #[builder(default)]
    snap_mode: FloatingHeaderSnapMode,
    #[builder(default = Duration::from_millis(300))]
    snap_duration: Duration,
    #[builder(default = Curve::EaseInOut)]
    snap_curve: Curve,
    #[builder(default, setter(strip_option))]
    animation_style: Option<incular_animation::AnimationStyle>,
}

impl SliverFloatingHeader {
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            child: child.into(),
            snap: true,
            snap_mode: FloatingHeaderSnapMode::Overlay,
            snap_duration: Duration::from_millis(300),
            snap_curve: Curve::EaseInOut,
            animation_style: None,
        }
    }

    /// Enables (default) or disables snap-to-edge when a scroll activity ends
    /// with the header partially revealed. A new activity interrupts the
    /// animation even before the offset moves, preserving the current
    /// presentation. Under reduced motion the endpoint resolves immediately
    /// without animating.
    #[must_use]
    pub fn snap(mut self, value: bool) -> Self {
        self.snap = value;
        self
    }

    /// Flutter's `snapMode`: `Overlay` (default) or `Scroll` layout while snapping.
    #[must_use]
    pub fn snap_mode(mut self, mode: FloatingHeaderSnapMode) -> Self {
        self.snap_mode = mode;
        self
    }

    /// Overrides reveal and conceal snap timing independently. Unspecified
    /// fields retain the common snap duration and curve.
    #[must_use]
    pub fn animation_style(mut self, style: incular_animation::AnimationStyle) -> Self {
        self.animation_style = Some(style);
        self
    }

    /// Duration of snap animations (Flutter's `animationStyle.duration`).
    #[must_use]
    pub fn snap_duration(mut self, duration: Duration) -> Self {
        self.snap_duration = duration;
        self
    }

    /// Curve of snap animations (Flutter's `animationStyle.curve`).
    #[must_use]
    pub fn snap_curve(mut self, curve: Curve) -> Self {
        self.snap_curve = curve;
        self
    }
}

impl Sliver for SliverFloatingHeader {
    fn build(&self, controller: &ScrollController) -> Widget {
        self.build_with_config(controller, Axis::Vertical, false)
    }

    fn build_with_config(
        &self,
        controller: &ScrollController,
        axis: Axis,
        reverse: bool,
    ) -> Widget {
        SliverPersistentHeader::new(
            widget_main_extent_hint(&self.child, axis)
                .unwrap_or(DEFAULT_LAZY_ITEM_EXTENT)
                .max(1.0),
            self.child.clone(),
        )
        .pinned(false)
        .build_with_config(controller, axis, reverse)
    }

    fn create_render_sliver(
        &self,
        controller: &ScrollController,
        axis: Axis,
        _reverse: bool,
    ) -> Box<dyn RenderSliver> {
        let base = incular_animation::AnimationStyle::new()
            .duration(self.snap_duration)
            .reverse_duration(self.snap_duration)
            .curve(self.snap_curve.clone())
            .reverse_curve(self.snap_curve.clone());
        let style = match &self.animation_style {
            Some(overrides) => base.merge(overrides.clone()),
            None => base,
        };
        Box::new(FloatingHeaderRenderSliver::new(
            controller,
            self.child.clone(),
            widget_main_extent_hint(&self.child, axis)
                .unwrap_or(DEFAULT_LAZY_ITEM_EXTENT)
                .max(1.),
            self.snap,
            self.snap_mode,
            style,
        ))
    }
}

/// Scroll behavior of a resizing header.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SliverHeaderScrollBehavior {
    /// Collapse, then scroll the minimum extent out of view.
    Scroll,
    /// Keep the collapsed header at the viewport edge.
    #[default]
    Pinned,
    /// Reveal the header immediately when scrolling reverses.
    Floating,
    /// Keep the minimum extent visible and expand on scroll reversal.
    FloatingPinned,
}

/// Response of a resizing header to leading overscroll.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SliverHeaderOverscrollBehavior {
    /// Preserve the header extent and translate with the viewport.
    #[default]
    Translate,
    /// Expand into leading overscroll without increasing logical scroll extent.
    Stretch,
}

/// Controls when an over-scrolled persistent header invokes its callback.
#[derive(Clone)]
pub struct OverScrollHeaderStretchConfiguration {
    stretch_trigger_offset: f32,
    on_stretch_trigger: Option<Rc<dyn Fn()>>,
}

impl Default for OverScrollHeaderStretchConfiguration {
    fn default() -> Self {
        Self::new(100.)
    }
}

impl OverScrollHeaderStretchConfiguration {
    #[must_use]
    pub const fn new(stretch_trigger_offset: f32) -> Self {
        Self {
            stretch_trigger_offset,
            on_stretch_trigger: None,
        }
    }

    #[must_use]
    pub const fn stretch_trigger_offset(&self) -> f32 {
        self.stretch_trigger_offset
    }

    #[must_use]
    pub fn on_stretch_trigger(mut self, callback: impl Fn() + 'static) -> Self {
        self.on_stretch_trigger = Some(Rc::new(callback));
        self
    }

    pub(super) fn notify(&self) {
        if let Some(callback) = &self.on_stretch_trigger {
            callback();
        }
    }
}

/// Additional expansion bounds for a floating persistent header's
/// show-on-screen request. The header never shrinks to satisfy these bounds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PersistentHeaderShowOnScreenConfiguration {
    min_extent: f32,
    max_extent: f32,
}

impl Default for PersistentHeaderShowOnScreenConfiguration {
    fn default() -> Self {
        Self::new(f32::NEG_INFINITY, f32::INFINITY)
    }
}

impl PersistentHeaderShowOnScreenConfiguration {
    /// Values may be infinite; the header's own extents still limit expansion.
    ///
    /// # Panics
    ///
    /// Panics if either bound is NaN or the minimum exceeds the maximum.
    #[must_use]
    pub const fn new(min_show_on_screen_extent: f32, max_show_on_screen_extent: f32) -> Self {
        assert!(min_show_on_screen_extent <= max_show_on_screen_extent);
        Self {
            min_extent: min_show_on_screen_extent,
            max_extent: max_show_on_screen_extent,
        }
    }

    #[must_use]
    pub const fn min_show_on_screen_extent(self) -> f32 {
        self.min_extent
    }

    #[must_use]
    pub const fn max_show_on_screen_extent(self) -> f32 {
        self.max_extent
    }

    pub(super) fn limit(self, requested: f32) -> f32 {
        requested.clamp(self.min_extent, self.max_extent)
    }
}

/// Settings installed on a laid-out persistent sliver header.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PersistentHeaderLayoutSettings {
    pub stretch_trigger_offset: Option<f32>,
    pub show_on_screen: Option<PersistentHeaderShowOnScreenConfiguration>,
}

/// Header that shrinks from its maximum to minimum extent while scrolling.
/// The default scroll behavior pins the collapsed header.
/// Negative and non-finite bounds become zero; the effective maximum is at
/// least the minimum. Constructor and typed-builder paths use the same policy.
/// When `snap` is set, scroll-activity ends animate a partially revealed
/// floating header to the revealed or hidden edge (a floating-pinned header
/// to expanded or collapsed) over the shared neutral snap timing. Snapping
/// engages only for Floating/FloatingPinned behavior and stays inert
/// otherwise; it animates presentation only and never moves the logical
/// scroll extent or controller offset.
#[derive(TypedBuilder)]
pub struct SliverResizingHeader {
    #[builder(setter(transform = |extent: f32| SliverResizingHeader::normalize_extent(extent)))]
    min_extent: f32,
    #[builder(setter(transform = |extent: f32| SliverResizingHeader::normalize_extent(extent)))]
    max_extent: f32,
    #[builder(setter(into))]
    child: Widget,
    #[builder(default)]
    scroll_behavior: SliverHeaderScrollBehavior,
    #[builder(default)]
    overscroll_behavior: SliverHeaderOverscrollBehavior,
    #[builder(default)]
    snap: bool,
    #[builder(default = Duration::from_millis(300))]
    snap_duration: Duration,
    #[builder(default = Curve::EaseInOut)]
    snap_curve: Curve,
    #[builder(default, setter(strip_option))]
    show_on_screen_configuration: Option<PersistentHeaderShowOnScreenConfiguration>,
    #[builder(default, setter(strip_option))]
    stretch_configuration: Option<OverScrollHeaderStretchConfiguration>,
    /// Flutter `SliverPersistentHeaderDelegate.build(context, shrinkOffset,
    /// overlapsContent)`: builds the child during layout when needed.
    #[builder(default, setter(skip))]
    delegate: Option<PersistentHeaderBuilder>,
    #[builder(default, setter(skip))]
    extent_prototypes: Option<(Option<Widget>, Option<Widget>)>,
}

/// Builds a persistent header's child from its shrink offset and whether it
/// overlaps the content after it.
pub type PersistentHeaderBuilder = Rc<dyn Fn(f32, bool) -> Widget>;

impl SliverResizingHeader {
    fn normalize_extent(extent: f32) -> f32 {
        finite_non_negative(extent)
    }

    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(min_extent: f32, max_extent: f32, child: impl Into<Widget>) -> Self {
        Self {
            min_extent: Self::normalize_extent(min_extent),
            max_extent: Self::normalize_extent(max_extent),
            child: child.into(),
            scroll_behavior: SliverHeaderScrollBehavior::Pinned,
            overscroll_behavior: SliverHeaderOverscrollBehavior::Translate,
            snap: false,
            snap_duration: Duration::from_millis(300),
            snap_curve: Curve::EaseInOut,
            show_on_screen_configuration: None,
            stretch_configuration: None,
            delegate: None,
            extent_prototypes: None,
        }
    }

    /// Flutter's measured resizing header. The minimum defaults to zero;
    /// the maximum defaults to the child's dry size. Supplied prototypes
    /// are laid out without painting or participating in hit testing.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn from_prototypes(
        child: impl Into<Widget>,
        min_extent_prototype: Option<Widget>,
        max_extent_prototype: Option<Widget>,
    ) -> Self {
        Self {
            extent_prototypes: Some((min_extent_prototype, max_extent_prototype)),
            ..Self::new(0., 0., child)
        }
    }

    /// The optional retained prototype supplying the minimum extent.
    #[must_use]
    pub fn min_extent_prototype(&self) -> Option<&Widget> {
        self.extent_prototypes.as_ref()?.0.as_ref()
    }

    /// The optional retained prototype supplying the maximum extent.
    #[must_use]
    pub fn max_extent_prototype(&self) -> Option<&Widget> {
        self.extent_prototypes.as_ref()?.1.as_ref()
    }

    /// Flutter `SliverPersistentHeader(delegate: ...)`: a header between
    /// `min_extent` and `max_extent` whose child `build(shrink_offset,
    /// overlaps_content)` first runs during layout. It rebuilds when its
    /// layout inputs change or the child needs measurement. Flutter passes
    /// `min(scrollOffset, maxExtent)`, from the effective offset for
    /// floating headers. Scrolls away by default, as Flutter's
    /// `pinned: false, floating: false`; choose another behavior with
    /// [`scroll_behavior`](Self::scroll_behavior).
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn with_delegate<W>(
        min_extent: f32,
        max_extent: f32,
        build: impl Fn(f32, bool) -> W + 'static,
    ) -> Self
    where
        W: Into<Widget>,
    {
        let delegate: PersistentHeaderBuilder =
            Rc::new(move |shrink, overlaps| build(shrink, overlaps).into());
        Self {
            scroll_behavior: SliverHeaderScrollBehavior::Scroll,
            delegate: Some(delegate),
            ..Self::new(min_extent, max_extent, SizedBox::shrink())
        }
    }

    #[must_use]
    pub fn scroll_behavior(mut self, behavior: SliverHeaderScrollBehavior) -> Self {
        self.scroll_behavior = behavior;
        self
    }

    /// Enables snap-to-edge when a scroll activity ends with the header
    /// partially revealed. Engages only for Floating/FloatingPinned behavior;
    /// inert for Scroll/Pinned. A new activity interrupts the animation even
    /// before the offset moves, preserving the current presentation. Under
    /// reduced motion the endpoint resolves immediately without animating.
    #[must_use]
    pub fn snap(mut self, value: bool) -> Self {
        self.snap = value;
        self
    }

    /// Sets the floating persistent header's snap animation duration.
    #[must_use]
    pub fn snap_duration(mut self, duration: Duration) -> Self {
        self.snap_duration = duration;
        self
    }

    /// Sets the floating persistent header's snap animation curve.
    #[must_use]
    pub fn snap_curve(mut self, curve: Curve) -> Self {
        self.snap_curve = curve;
        self
    }

    /// Enables Flutter persistent-header stretch and its threshold separately
    /// from Incular's resizing-header overscroll policy.
    #[must_use]
    pub fn stretch_configuration(
        mut self,
        configuration: OverScrollHeaderStretchConfiguration,
    ) -> Self {
        self.stretch_configuration = Some(configuration);
        self
    }

    /// Lets a floating header expand to show a descendant's requested rect.
    /// Without this opt-in, requests only reveal through the viewport.
    #[must_use]
    pub fn show_on_screen_configuration(
        mut self,
        configuration: PersistentHeaderShowOnScreenConfiguration,
    ) -> Self {
        self.show_on_screen_configuration = Some(configuration);
        self
    }

    #[must_use]
    pub fn overscroll_behavior(mut self, behavior: SliverHeaderOverscrollBehavior) -> Self {
        self.overscroll_behavior = behavior;
        self
    }

    #[must_use]
    pub fn min_extent(&self) -> f32 {
        self.min_extent
    }

    #[must_use]
    pub fn max_extent(&self) -> f32 {
        self.max_extent.max(self.min_extent)
    }
}

impl Sliver for SliverResizingHeader {
    fn build(&self, controller: &ScrollController) -> Widget {
        self.build_with_config(controller, Axis::Vertical, false)
    }

    fn build_with_config(
        &self,
        controller: &ScrollController,
        axis: Axis,
        reverse: bool,
    ) -> Widget {
        if self.delegate.is_some() || self.extent_prototypes.is_some() {
            return single_sliver_viewport(
                controller.clone(),
                axis,
                reverse,
                ScrollPhysics::default(),
                DEFAULT_SLIVER_CACHE_EXTENT,
                Clip::HardEdge,
                self.create_render_sliver(controller, axis, reverse),
            );
        }
        SliverPersistentHeader::new(self.max_extent(), self.child.clone())
            .pinned(matches!(
                self.scroll_behavior,
                SliverHeaderScrollBehavior::Pinned | SliverHeaderScrollBehavior::FloatingPinned
            ))
            .build_with_config(controller, axis, reverse)
    }

    fn create_render_sliver(
        &self,
        controller: &ScrollController,
        _axis: Axis,
        _reverse: bool,
    ) -> Box<dyn RenderSliver> {
        let floating = matches!(
            self.scroll_behavior,
            SliverHeaderScrollBehavior::Floating | SliverHeaderScrollBehavior::FloatingPinned
        );
        let reveal_configuration = self
            .show_on_screen_configuration
            .filter(|_| floating || self.scroll_behavior == SliverHeaderScrollBehavior::Pinned);
        let (snap_activity, snap_subscription) = snap_activity_subscription(
            controller,
            floating && (self.snap || reveal_configuration.is_some()),
            self.delegate.is_some(),
        );
        Box::new(ResizingHeaderRenderSliver {
            // Keep the semantic parent stable even when a static
            // header changes its scroll mode.
            child: if self.delegate.is_none() {
                super::layout::sliver_header_semantic_parent(self.child.clone())
            } else {
                self.child.clone()
            },
            delegate: self.delegate.clone(),
            delegate_sample: None,
            delegate_presentation: None,
            min_extent: self.min_extent(),
            max_extent: self.max_extent(),
            prototypes: self.extent_prototypes.as_ref().map(|(min, max)| {
                Box::new(super::layout::ResizingHeaderPrototypes::new(
                    min.clone(),
                    max.clone(),
                ))
            }),
            scroll_behavior: self.scroll_behavior,
            overscroll_behavior: self.overscroll_behavior,
            scroll_state: HeaderScrollState::default(),
            snap: self.snap,
            snap_duration: self.snap_duration,
            snap_curve: self.snap_curve.clone(),
            persistent_controller: (floating
                && (self.delegate.is_some() || reveal_configuration.is_some()))
            .then(|| controller.clone()),
            reveal_configuration,
            stretch_configuration: self.stretch_configuration.clone(),
            last_configured_stretch: 0.,
            reveal_frame: None,
            reduced_motion: Cell::new(false),
            snap_frame: Cell::new(HeaderSnapFrame::default()),
            snap_activity,
            _snap_subscription: snap_subscription,
        })
    }
}

/// Naturally measured header with typed scroll and overscroll policies.
///
/// The logical scroll extent is the child's measured main-axis extent under
/// an explicit validity lifecycle: an unverified estimate first, then a
/// measurement tied to the cross extent it was recorded under. Estimates
/// always measure unbounded first — even mid-overscroll — so stretched
/// samples can never become logical extent. Stretched layouts present
/// `natural + leading overlap` without growing the scroll range and return
/// to the current measurement when overscroll ends; a cross change demotes
/// back to an estimate for revalidation. Replacing a viewport descriptor
/// seeds the new header from the predecessor's validated value (never
/// validity itself), so equivalent replacements stay range-stable while
/// changed content re-establishes itself. The default scroll behavior pins
/// and the default overscroll translates. When `snap` is set, scroll-activity
/// ends animate a partially revealed floating header to the revealed or
/// hidden edge over the shared neutral snap timing. Snapping engages only
/// for Floating/FloatingPinned behavior and stays inert otherwise; a running
/// snap never survives descriptor replacement because the extent basis
/// revalidates, and it animates presentation only.
#[derive(TypedBuilder)]
pub struct SliverNaturalHeader {
    #[builder(setter(into))]
    child: Widget,
    #[builder(default)]
    scroll_behavior: SliverHeaderScrollBehavior,
    #[builder(default)]
    overscroll_behavior: SliverHeaderOverscrollBehavior,
    #[builder(default)]
    snap: bool,
}

impl SliverNaturalHeader {
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            child: child.into(),
            scroll_behavior: SliverHeaderScrollBehavior::Pinned,
            overscroll_behavior: SliverHeaderOverscrollBehavior::Translate,
            snap: false,
        }
    }

    #[must_use]
    pub fn scroll_behavior(mut self, behavior: SliverHeaderScrollBehavior) -> Self {
        self.scroll_behavior = behavior;
        self
    }

    /// Enables snap-to-edge when a scroll activity ends with the header
    /// partially revealed. Engages only for Floating/FloatingPinned behavior;
    /// inert for Scroll/Pinned. A new activity interrupts the animation even
    /// before the offset moves, preserving the current presentation. Under
    /// reduced motion the endpoint resolves immediately without animating.
    #[must_use]
    pub fn snap(mut self, value: bool) -> Self {
        self.snap = value;
        self
    }

    #[must_use]
    pub fn overscroll_behavior(mut self, behavior: SliverHeaderOverscrollBehavior) -> Self {
        self.overscroll_behavior = behavior;
        self
    }
}

impl Sliver for SliverNaturalHeader {
    fn build(&self, controller: &ScrollController) -> Widget {
        self.build_with_config(controller, Axis::Vertical, false)
    }

    fn build_with_config(
        &self,
        controller: &ScrollController,
        axis: Axis,
        reverse: bool,
    ) -> Widget {
        match self.scroll_behavior {
            SliverHeaderScrollBehavior::Scroll => SliverToBoxAdapter::new(self.child.clone())
                .build_with_config(controller, axis, reverse),
            SliverHeaderScrollBehavior::Floating => SliverPersistentHeader::new(
                widget_main_extent_hint(&self.child, axis)
                    .unwrap_or(DEFAULT_LAZY_ITEM_EXTENT)
                    .max(1.),
                self.child.clone(),
            )
            .pinned(false)
            .build_with_config(controller, axis, reverse),
            SliverHeaderScrollBehavior::Pinned | SliverHeaderScrollBehavior::FloatingPinned => {
                Widget::persistent_header_with_config(
                    controller.clone(),
                    self.child.clone(),
                    axis,
                    reverse,
                    true,
                )
            }
        }
    }

    fn create_render_sliver(
        &self,
        controller: &ScrollController,
        axis: Axis,
        _reverse: bool,
    ) -> Box<dyn RenderSliver> {
        let floating = matches!(
            self.scroll_behavior,
            SliverHeaderScrollBehavior::Floating | SliverHeaderScrollBehavior::FloatingPinned
        );
        let (snap_activity, snap_subscription) =
            snap_activity_subscription(controller, self.snap && floating, false);
        Box::new(NaturalHeaderRenderSliver {
            child: self.child.clone(),
            scroll_behavior: self.scroll_behavior,
            overscroll_behavior: self.overscroll_behavior,
            extent: Cell::new(NaturalHeaderExtent::Estimate(
                widget_main_extent_hint(&self.child, axis)
                    .unwrap_or(DEFAULT_LAZY_ITEM_EXTENT)
                    .max(0.),
            )),
            presentation: Cell::new(HeaderPresentation::Settled),
            last_cross: Cell::new(0.),
            sample_unbounded: Cell::new(true),
            scroll_state: HeaderScrollState::default(),
            snap: self.snap,
            reduced_motion: Cell::new(false),
            snap_frame: Cell::new(HeaderSnapFrame::default()),
            snap_activity,
            _snap_subscription: snap_subscription,
        })
    }
}

/// Sliver overlap absorber for nested scroll view coordinators.
#[derive(TypedBuilder)]
pub struct SliverOverlapAbsorber {
    #[builder(setter(transform = |sliver: impl Sliver + 'static| {
        Box::new(sliver) as Box<dyn Sliver>
    }))]
    sliver: Box<dyn Sliver>,
    #[builder(default)]
    handle: SliverOverlapHandle,
}

impl SliverOverlapAbsorber {
    #[must_use]
    pub fn new(sliver: impl Sliver + 'static) -> Self {
        Self {
            sliver: Box::new(sliver),
            handle: SliverOverlapHandle::new(),
        }
    }

    /// Uses the same overlap handle as the inner injector when a header
    /// descriptor is rebuilt in response to scroll state.
    #[must_use]
    pub fn with_handle(mut self, handle: SliverOverlapHandle) -> Self {
        self.handle = handle;
        self
    }

    /// Returns the handle consumed by an inner `SliverOverlapInjector`.
    #[must_use]
    pub fn handle(&self) -> SliverOverlapHandle {
        self.handle.clone()
    }
}

impl Sliver for SliverOverlapAbsorber {
    fn build(&self, controller: &ScrollController) -> Widget {
        self.sliver.build(controller)
    }

    fn create_render_sliver(
        &self,
        controller: &ScrollController,
        axis: Axis,
        reverse: bool,
    ) -> Box<dyn RenderSliver> {
        Box::new(OverlapAbsorberRenderSliver {
            inner: RefCell::new(self.sliver.create_render_sliver(controller, axis, reverse)),
            handle: self.handle.clone(),
        })
    }
}

/// Sliver overlap injector for nested scroll view coordinators.
pub struct SliverOverlapInjector {
    handle: SliverOverlapHandle,
}

impl Default for SliverOverlapInjector {
    fn default() -> Self {
        Self::new()
    }
}

impl SliverOverlapInjector {
    /// An inert zero-overlap injector. Use `with_handle` for a paired
    /// injector that verifies its absorber has published the extent.
    #[must_use]
    pub fn new() -> Self {
        let handle = SliverOverlapHandle::new();
        handle.set_extent(0.);
        Self { handle }
    }

    /// Creates an injector backed by an absorber's shared handle.
    #[must_use]
    pub fn with_handle(handle: SliverOverlapHandle) -> Self {
        Self { handle }
    }

    /// Naming-compatible constructor for code that mirrors Flutter's
    /// `SliverOverlapInjector` factory style.
    #[must_use]
    pub fn new_with_handle(handle: SliverOverlapHandle) -> Self {
        Self::with_handle(handle)
    }

    #[must_use]
    pub fn overlap_extent(&self) -> f32 {
        self.handle.extent()
    }
}

impl Sliver for SliverOverlapInjector {
    fn build(&self, _controller: &ScrollController) -> Widget {
        crate::layout::SizedBox::shrink().into()
    }

    fn create_render_sliver(
        &self,
        _controller: &ScrollController,
        _axis: Axis,
        _reverse: bool,
    ) -> Box<dyn RenderSliver> {
        Box::new(OverlapInjectorRenderSliver {
            handle: self.handle.clone(),
        })
    }
}
