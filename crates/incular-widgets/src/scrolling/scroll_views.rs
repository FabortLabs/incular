use super::masonry::{Masonry, MasonryRenderSliver};
use super::*;
use incular_core::finite_non_negative;
use std::rc::Weak;

/// A first-class scrollable box that scrolls a single child.
#[derive(Clone, TypedBuilder)]
pub struct SingleChildScrollView {
    #[builder(setter(into))]
    child: Widget,
    #[builder(default = WidgetDefaults::DEFAULT.scroll_direction)]
    scroll_direction: Axis,
    #[builder(default = false)]
    reverse: bool,
    #[builder(default, setter(strip_option))]
    padding: Option<EdgeInsets>,
    #[builder(default, setter(strip_option))]
    controller: Option<ScrollController>,
    #[builder(default, setter(strip_option))]
    primary: Option<bool>,
    #[builder(default, setter(strip_option))]
    physics: Option<ScrollPhysics>,
    /// Overrides the default 50-pixel line and 80%-viewport page increments.
    #[builder(default, setter(transform = |calculator: impl Fn(ScrollIncrementDetails) -> f32 + 'static| {
        Some(ScrollIncrementCalculator::new(calculator))
    }))]
    increment_calculator: Option<ScrollIncrementCalculator>,
    /// Flutter `clipBehavior`; defaults to `Clip.hardEdge`.
    #[builder(default = WidgetDefaults::DEFAULT.scroll_clip_behavior)]
    clip_behavior: Clip,
    /// Flutter `keyboardDismissBehavior`; when unset, inherits the nearest
    /// `ScrollConfiguration` (manual by default).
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
    #[builder(default, setter(transform = |id: impl Into<String>| incular_core::RestorationKey::new(id).ok()))]
    restoration_id: Option<incular_core::RestorationKey>,
}

impl SingleChildScrollView {
    /// Creates a scrollable single-child viewport.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            child: child.into(),
            scroll_direction: WidgetDefaults::DEFAULT.scroll_direction,
            reverse: false,
            padding: None,
            controller: None,
            primary: None,
            physics: None,
            clip_behavior: WidgetDefaults::DEFAULT.scroll_clip_behavior,
            keyboard_dismiss_behavior: None,
            drag_start_behavior: DragStartBehavior::Start,
            hit_test_behavior: crate::gestures::HitTestBehavior::Opaque,
            page_storage_key: None,
            restoration_id: None,
            increment_calculator: None,
        }
    }

    /// Sets the scroll axis.
    #[must_use]
    pub fn scroll_direction(mut self, direction: Axis) -> Self {
        self.scroll_direction = direction;
        self
    }

    /// Returns the configured scroll axis.
    #[must_use]
    pub fn get_scroll_direction(&self) -> Axis {
        self.scroll_direction
    }

    /// Sets whether the scroll view scrolls in reverse.
    #[must_use]
    pub fn reverse(mut self, reverse: bool) -> Self {
        self.reverse = reverse;
        self
    }

    /// Sets inner padding around the scrollable child.
    #[must_use]
    pub fn padding(mut self, padding: EdgeInsets) -> Self {
        self.padding = Some(padding);
        self
    }

    /// Attaches an external [`ScrollController`].
    #[must_use]
    pub fn controller(mut self, controller: ScrollController) -> Self {
        self.controller = Some(controller);
        self
    }

    /// Forces or opts out of inheriting the nearest primary controller.
    #[must_use]
    pub fn primary(mut self, primary: bool) -> Self {
        self.primary = Some(primary);
        self
    }

    /// Returns the declared primary policy. None resolves from the platform,
    /// scroll axis, and inherited controller at mount rather than forcing true.
    #[must_use]
    pub const fn primary_value(&self) -> Option<bool> {
        self.primary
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

    /// Whether a user-driven scroll update dismisses the keyboard.
    #[must_use]
    pub fn keyboard_dismiss_behavior(
        mut self,
        behavior: crate::ScrollViewKeyboardDismissBehavior,
    ) -> Self {
        self.keyboard_dismiss_behavior = Some(behavior);
        self
    }

    /// Sets where a scroll drag measures its start from (Flutter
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

    /// Saves the scroll position in the nearest restoration scope.
    #[must_use]
    pub fn restoration_id(mut self, id: impl Into<String>) -> Self {
        self.restoration_id = incular_core::RestorationKey::new(id).ok();
        self
    }
}

/// The physics a view without its own inherits from the ambient `ScrollBehavior`.
#[derive(Clone, Copy)]
pub(super) enum InheritedPhysics {
    Scroll,
    Page,
}

/// Hands a view without physics of its own to the ambient `ScrollBehavior`.
pub(super) fn inherit_physics(widget: Widget, inherit: Option<InheritedPhysics>) -> Widget {
    match inherit {
        Some(InheritedPhysics::Page) => widget.inherit_scroll_physics(true),
        Some(InheritedPhysics::Scroll) => widget.inherit_scroll_physics(false),
        None => widget,
    }
}

/// Whether a ScrollView declares always-scrollable physics by default.
pub(super) const fn uses_primary_scrollability(
    has_controller: bool,
    primary: Option<bool>,
    axis: Axis,
) -> bool {
    match primary {
        Some(value) => value,
        None => !has_controller && matches!(axis, Axis::Vertical),
    }
}

/// Creates a local position eligible to inherit a surrounding nested scope.
pub(super) fn scroll_view_controller(
    controller: &mut Option<ScrollController>,
    primary: Option<bool>,
    axis: Axis,
) -> ScrollController {
    assert!(
        controller.is_none() || primary != Some(true),
        "a primary scroll view cannot also receive an explicit controller",
    );
    let position = controller
        .get_or_insert_with(|| {
            ScrollController::new()
                .with_nested_scope_participation(axis == Axis::Vertical && primary != Some(false))
        })
        .clone();
    if primary == Some(false) {
        position.with_nested_scope_participation(false)
    } else {
        position
    }
}

impl From<SingleChildScrollView> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(mut value: SingleChildScrollView) -> Self {
        let primary = PrimaryScrollSelection::for_view(value.controller.is_some(), value.primary);
        let controller =
            scroll_view_controller(&mut value.controller, value.primary, value.scroll_direction);
        let key = value.page_storage_key.take();
        let increment_calculator = value.increment_calculator.take();
        let inherit = value.physics.is_none().then_some(InheritedPhysics::Scroll);
        let mut viewport = single_child_scroll_view_widget(value)
            .with_scroll_increment_calculator(increment_calculator);
        if let WidgetKind::Scroll {
            primary_selection,
            owns_scroll_position,
            ..
        } = viewport.kind_mut()
        {
            *primary_selection = primary;
            *owns_scroll_position = true;
        }
        let viewport = inherit_physics(viewport, inherit)
            .written_as("SingleChildScrollView", crate::CreationSite::here());
        keep_scroll_offset(viewport, &controller, key)
    }
}
fn single_child_scroll_view_widget(value: SingleChildScrollView) -> Widget {
    let child = if let Some(padding) = value.padding {
        Padding::new(padding, value.child).into()
    } else {
        value.child
    };
    let controller = value.controller.unwrap_or_default();
    let mut viewport = Widget::scroll_view_with_options(
        controller,
        child,
        value.scroll_direction,
        value.reverse,
        value.physics.unwrap_or_default(),
        value.clip_behavior,
        value.drag_start_behavior,
        value.hit_test_behavior,
    );
    if let WidgetKind::Scroll {
        keyboard_dismiss,
        restoration_id,
        ..
    } = viewport.kind_mut()
    {
        *keyboard_dismiss = value.keyboard_dismiss_behavior;
        *restoration_id = value.restoration_id.map(Rc::new);
    }
    viewport
}

/// Delegate governing two-dimensional grid layout.
///
/// This is the Rust representation of Flutter's `SliverGridDelegate`. The
/// delegate owns grid policy; `GridView` and `SliverGrid` only provide the
/// child source and viewport. Keeping those responsibilities separate avoids
/// the old `cross_axis_count`/`row_extent` constructor workaround.
#[derive(Clone, Debug, PartialEq)]
pub enum SliverGridDelegate {
    FixedCrossAxisCount {
        cross_axis_count: usize,
        main_axis_spacing: f32,
        cross_axis_spacing: f32,
        child_aspect_ratio: f32,
        main_axis_extent: Option<f32>,
    },
    MaxCrossAxisExtent {
        max_cross_axis_extent: f32,
        main_axis_spacing: f32,
        cross_axis_spacing: f32,
        child_aspect_ratio: f32,
        main_axis_extent: Option<f32>,
    },
}

impl SliverGridDelegate {
    /// Creates a delegate with a fixed number of children on the cross axis.
    #[must_use]
    pub fn fixed_cross_axis_count(cross_axis_count: usize) -> Self {
        Self::FixedCrossAxisCount {
            cross_axis_count: cross_axis_count.max(1),
            main_axis_spacing: 0.,
            cross_axis_spacing: 0.,
            child_aspect_ratio: 1.,
            main_axis_extent: None,
        }
    }

    /// Creates a delegate that derives the cross-axis count from the
    /// available extent and a maximum tile extent.
    #[must_use]
    pub fn max_cross_axis_extent(max_cross_axis_extent: f32) -> Self {
        debug_assert!(max_cross_axis_extent > 0., "maxCrossAxisExtent > 0");
        Self::MaxCrossAxisExtent {
            max_cross_axis_extent: if max_cross_axis_extent > 0. {
                max_cross_axis_extent
            } else {
                1.
            },
            main_axis_spacing: 0.,
            cross_axis_spacing: 0.,
            child_aspect_ratio: 1.,
            main_axis_extent: None,
        }
    }

    #[must_use]
    pub fn main_axis_spacing(mut self, spacing: f32) -> Self {
        let spacing = finite_non_negative(spacing);
        match &mut self {
            Self::FixedCrossAxisCount {
                main_axis_spacing, ..
            }
            | Self::MaxCrossAxisExtent {
                main_axis_spacing, ..
            } => *main_axis_spacing = spacing,
        }
        self
    }

    #[must_use]
    pub fn cross_axis_spacing(mut self, spacing: f32) -> Self {
        let spacing = finite_non_negative(spacing);
        match &mut self {
            Self::FixedCrossAxisCount {
                cross_axis_spacing, ..
            }
            | Self::MaxCrossAxisExtent {
                cross_axis_spacing, ..
            } => *cross_axis_spacing = spacing,
        }
        self
    }

    #[must_use]
    pub fn child_aspect_ratio(mut self, ratio: f32) -> Self {
        let ratio = if ratio.is_finite() {
            ratio.max(f32::EPSILON)
        } else {
            1.
        };
        match &mut self {
            Self::FixedCrossAxisCount {
                child_aspect_ratio, ..
            }
            | Self::MaxCrossAxisExtent {
                child_aspect_ratio, ..
            } => *child_aspect_ratio = ratio,
        }
        self
    }

    #[must_use]
    pub fn main_axis_extent(mut self, extent: f32) -> Self {
        self.set_main_axis_extent(extent);
        self
    }

    fn set_main_axis_extent(&mut self, extent: f32) {
        debug_assert!(
            extent >= 0.,
            "mainAxisExtent == null || mainAxisExtent >= 0"
        );
        let extent = extent.is_finite().then_some(extent.max(0.));
        match self {
            Self::FixedCrossAxisCount {
                main_axis_extent, ..
            }
            | Self::MaxCrossAxisExtent {
                main_axis_extent, ..
            } => *main_axis_extent = extent,
        }
    }

    /// Resolves the regular tile geometry against the sliver's current
    /// available cross extent and physical cross-axis direction.
    #[must_use]
    pub fn get_layout(&self, constraints: SliverConstraints) -> SliverGridRegularTileLayout {
        let cross_extent = constraints.cross_axis_extent.max(0.);
        let columns = self.cross_axis_count(cross_extent);
        let cross_spacing = self.resolved_cross_axis_spacing();
        let child_cross = (cross_extent - cross_spacing * columns.saturating_sub(1) as f32).max(0.)
            / columns as f32;
        let child_main = self.resolve_main_axis_extent(cross_extent, columns);
        let reverse_cross_axis = constraints.cross_axis_direction.is_reversed();
        SliverGridRegularTileLayout::new(
            columns,
            child_main + self.resolved_main_axis_spacing(),
            child_cross + cross_spacing,
            child_main,
            child_cross,
            reverse_cross_axis,
        )
    }

    fn cross_axis_count(&self, available_extent: f32) -> usize {
        match *self {
            Self::FixedCrossAxisCount {
                cross_axis_count, ..
            } => cross_axis_count.max(1),
            Self::MaxCrossAxisExtent {
                max_cross_axis_extent,
                cross_axis_spacing,
                ..
            } => (available_extent.max(0.) / (max_cross_axis_extent + cross_axis_spacing))
                .ceil()
                .max(1.) as usize,
        }
    }

    pub(super) fn resolved_cross_axis_spacing(&self) -> f32 {
        match *self {
            Self::FixedCrossAxisCount {
                cross_axis_spacing, ..
            }
            | Self::MaxCrossAxisExtent {
                cross_axis_spacing, ..
            } => cross_axis_spacing,
        }
    }

    pub(super) fn resolved_main_axis_spacing(&self) -> f32 {
        match *self {
            Self::FixedCrossAxisCount {
                main_axis_spacing, ..
            }
            | Self::MaxCrossAxisExtent {
                main_axis_spacing, ..
            } => main_axis_spacing,
        }
    }

    pub(super) fn resolve_main_axis_extent(&self, cross_axis_extent: f32, columns: usize) -> f32 {
        let (main_axis_extent, child_aspect_ratio) = match *self {
            Self::FixedCrossAxisCount {
                main_axis_extent,
                child_aspect_ratio,
                ..
            }
            | Self::MaxCrossAxisExtent {
                main_axis_extent,
                child_aspect_ratio,
                ..
            } => (main_axis_extent, child_aspect_ratio),
        };
        if let Some(extent) = main_axis_extent {
            return extent;
        }
        let spacing = self.resolved_cross_axis_spacing() * columns.saturating_sub(1) as f32;
        (cross_axis_extent - spacing).max(0.)
            / columns.max(1) as f32
            / child_aspect_ratio.max(f32::EPSILON)
    }
}

impl Default for SliverGridDelegate {
    fn default() -> Self {
        Self::fixed_cross_axis_count(WidgetDefaults::DEFAULT.grid_cross_axis_count)
    }
}

/// Content strategies for [`ListView`].
#[derive(Clone)]
enum ListViewStrategy {
    Children(Vec<Widget>),
    Custom(Rc<dyn SliverChildDelegate>),
    Builder {
        item_count: usize,
        unbounded: bool,
        builder: LazyBoxBuilder,
        separated: bool,
    },
}

pub(super) fn separated_slot_count(items: usize) -> usize {
    items.checked_sub(1).map_or(0, |last| {
        last.checked_mul(2)
            .and_then(|slot| slot.checked_add(1))
            .expect("separated list slot count overflow")
    })
}

pub(super) fn automatic_keep_alive_builder(
    build: Rc<dyn Fn(usize) -> Widget>,
    enabled: bool,
) -> Rc<dyn Fn(usize) -> Widget> {
    if enabled {
        Rc::new(move |index| build(index).with_implicit_keep_alive_scope())
    } else {
        build
    }
}

/// A first-class list descriptor supporting static children and lazy virtualized item builders.
#[derive(Clone, TypedBuilder)]
#[builder(builder_method(name = typed_builder))]
pub struct ListView {
    #[builder(default, setter(transform = |children: impl IntoIterator<Item = impl Into<Widget>>| {
        children.into_iter().map(Into::into).collect::<Vec<Widget>>()
    }))]
    children: Vec<Widget>,
    #[builder(default, setter(skip))]
    strategy: Option<ListViewStrategy>,
    #[builder(default, setter(skip))]
    item_extent: Option<f32>,
    #[builder(default, setter(skip))]
    item_extent_builder: Option<ListItemExtentBuilder>,
    #[builder(default, setter(skip))]
    prototype_item: Option<Widget>,
    #[builder(default, setter(skip))]
    find_child_index: Option<FindChildIndex>,
    #[builder(default = WidgetDefaults::DEFAULT.scroll_direction)]
    scroll_direction: Axis,
    #[builder(default = false)]
    reverse: bool,
    #[builder(default = false)]
    shrink_wrap: bool,
    #[builder(default = true)]
    add_automatic_keep_alives: bool,
    #[builder(default = true)]
    add_semantic_indexes: bool,
    /// Opts built-in lists into an independent repaint boundary per item.
    /// Custom delegates control their own boundaries.
    #[builder(default = false)]
    add_repaint_boundaries: bool,
    #[builder(default, setter(strip_option))]
    controller: Option<ScrollController>,
    #[builder(default, setter(transform = |items: &ItemScrollController| Some(items.clone())))]
    item_controller: Option<ItemScrollController>,
    #[builder(default, setter(strip_option))]
    primary: Option<bool>,
    #[builder(default, setter(strip_option))]
    padding: Option<EdgeInsets>,
    #[builder(default, setter(strip_option, into))]
    cache_extent: Option<ScrollCacheExtent>,
    #[builder(default, setter(strip_option))]
    semantic_child_count: Option<usize>,
    #[builder(default, setter(strip_option))]
    physics: Option<ScrollPhysics>,
    /// Overrides the default 50-pixel line and 80%-viewport page increments.
    #[builder(default, setter(transform = |calculator: impl Fn(ScrollIncrementDetails) -> f32 + 'static| {
        Some(ScrollIncrementCalculator::new(calculator))
    }))]
    increment_calculator: Option<ScrollIncrementCalculator>,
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
    #[builder(default, setter(transform = |id: impl Into<String>| incular_core::RestorationKey::new(id).ok()))]
    restoration_id: Option<incular_core::RestorationKey>,
}

impl Default for ListView {
    fn default() -> Self {
        Self::typed_builder().build()
    }
}

impl ListView {
    /// Declared scroll physics before composition with the ambient behavior.
    #[must_use]
    pub fn configured_physics(&self) -> Option<ScrollPhysics> {
        self.physics.or_else(|| {
            uses_primary_scrollability(
                self.controller.is_some(),
                self.primary,
                self.scroll_direction,
            )
            .then_some(ScrollPhysics::ALWAYS_SCROLLABLE)
        })
    }

    /// The explicit primary request, or None to use the inherited policy.
    #[must_use]
    pub const fn primary_setting(&self) -> Option<bool> {
        self.primary
    }

    /// Creates a ListView from an explicit collection of child widgets.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(children: impl IntoIterator<Item = impl Into<Widget>>) -> Self {
        Self {
            children: crate::util::widgets(children),
            strategy: None,
            item_extent: None,
            item_extent_builder: None,
            prototype_item: None,
            find_child_index: None,
            scroll_direction: WidgetDefaults::DEFAULT.scroll_direction,
            reverse: false,
            shrink_wrap: false,
            add_automatic_keep_alives: true,
            add_semantic_indexes: true,
            add_repaint_boundaries: false,
            controller: None,
            item_controller: None,
            primary: None,
            padding: None,
            cache_extent: None,
            semantic_child_count: None,
            physics: None,
            clip_behavior: WidgetDefaults::DEFAULT.scroll_clip_behavior,
            keyboard_dismiss_behavior: None,
            drag_start_behavior: DragStartBehavior::Start,
            hit_test_behavior: crate::gestures::HitTestBehavior::Opaque,
            page_storage_key: None,
            restoration_id: None,
            increment_calculator: None,
        }
    }

    /// Creates a lazily virtualized ListView. A builder returning an optional
    /// widget may end the list early with `None`.
    ///
    /// The count cannot be negative.
    /// ```compile_fail
    /// use incular_widgets::{ListView, SizedBox};
    /// let _ = ListView::builder(-1, |_| SizedBox::new());
    /// ```
    #[must_use]
    pub fn builder<W>(item_count: usize, builder: impl Fn(usize) -> W + 'static) -> Self
    where
        W: ScrollItemBuilderResult + 'static,
    {
        Self {
            children: Vec::new(),
            strategy: Some(ListViewStrategy::Builder {
                item_count,
                unbounded: false,
                builder: LazyBoxBuilder::from_items(builder),
                separated: false,
            }),
            item_extent: None,
            item_extent_builder: None,
            prototype_item: None,
            find_child_index: None,
            scroll_direction: WidgetDefaults::DEFAULT.scroll_direction,
            reverse: false,
            shrink_wrap: false,
            add_automatic_keep_alives: true,
            add_semantic_indexes: true,
            add_repaint_boundaries: false,
            controller: None,
            item_controller: None,
            primary: None,
            padding: None,
            cache_extent: None,
            semantic_child_count: None,
            physics: None,
            clip_behavior: WidgetDefaults::DEFAULT.scroll_clip_behavior,
            keyboard_dismiss_behavior: None,
            drag_start_behavior: DragStartBehavior::Start,
            hit_test_behavior: crate::gestures::HitTestBehavior::Opaque,
            page_storage_key: None,
            restoration_id: None,
            increment_calculator: None,
        }
    }

    /// Creates a lazy list without an app-supplied count. Return `None`
    /// to end the contiguous sequence. Unmeasured slots take no space in
    /// the extent index.
    #[must_use]
    pub fn builder_unbounded<W>(builder: impl Fn(usize) -> W + 'static) -> Self
    where
        W: ScrollItemBuilderResult + 'static,
    {
        let mut view = Self::builder(SliverChildId::MAX_LAZY_SLOTS, builder);
        if let Some(ListViewStrategy::Builder { unbounded, .. }) = &mut view.strategy {
            *unbounded = true;
        }
        view
    }

    /// Creates a ListView whose lazy children and wrapping policies are
    /// supplied by a sliver child delegate (Flutter's `ListView.custom`).
    #[must_use]
    pub fn custom(delegate: impl SliverChildDelegate + 'static) -> Self {
        Self {
            strategy: Some(ListViewStrategy::Custom(Rc::new(delegate))),
            // The delegate already owns repaint, semantics and keep-alive wrappers.
            add_automatic_keep_alives: false,
            ..Self::new(std::iter::empty::<Widget>())
        }
    }

    /// Creates a lazily virtualized ListView with alternating separator items.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn separated<W, S>(
        item_count: usize,
        item_builder: impl Fn(usize) -> W + 'static,
        separator_builder: impl Fn(usize) -> S + 'static,
    ) -> Self
    where
        W: ScrollItemBuilderResult + 'static,
        S: Into<Widget> + 'static,
    {
        let total_count = separated_slot_count(item_count);
        Self {
            children: Vec::new(),
            strategy: Some(ListViewStrategy::Builder {
                item_count: total_count,
                unbounded: false,
                separated: true,
                builder: LazyBoxBuilder::from_separated(item_builder, separator_builder),
            }),
            item_extent: None,
            item_extent_builder: None,
            prototype_item: None,
            find_child_index: None,
            scroll_direction: WidgetDefaults::DEFAULT.scroll_direction,
            reverse: false,
            shrink_wrap: false,
            add_automatic_keep_alives: true,
            add_semantic_indexes: true,
            add_repaint_boundaries: false,
            controller: None,
            item_controller: None,
            primary: None,
            padding: None,
            cache_extent: None,
            semantic_child_count: None,
            physics: None,
            clip_behavior: WidgetDefaults::DEFAULT.scroll_clip_behavior,
            keyboard_dismiss_behavior: None,
            drag_start_behavior: DragStartBehavior::Start,
            hit_test_behavior: crate::gestures::HitTestBehavior::Opaque,
            page_storage_key: None,
            restoration_id: None,
            increment_calculator: None,
        }
    }

    /// Supplies the new sliver child index for a key when a lazy
    /// delegate is rebuilt. Separated lists count their separators here.
    /// The callback is not called on initial layout or ordinary scrolling.
    #[must_use]
    pub fn find_child_index_callback(
        mut self,
        callback: impl Fn(&WidgetKey) -> Option<usize> + 'static,
    ) -> Self {
        self.find_child_index = Some(Rc::new(callback));
        self
    }

    /// Supplies the new item index without counting separators.
    #[must_use]
    pub fn find_item_index_callback(
        mut self,
        callback: impl Fn(&WidgetKey) -> Option<usize> + 'static,
    ) -> Self {
        let stride = if matches!(
            self.strategy,
            Some(ListViewStrategy::Builder {
                separated: true,
                ..
            })
        ) {
            2
        } else {
            1
        };
        self.find_child_index = Some(Rc::new(move |key| callback(key)?.checked_mul(stride)));
        self
    }

    /// Whether the delegate installs an automatic keep-alive listener
    /// around each materialized item. Defaults to true.
    #[must_use]
    pub fn add_automatic_keep_alives(mut self, enabled: bool) -> Self {
        self.add_automatic_keep_alives = enabled;
        self
    }

    /// Controls generated semantic indexes for built-in children and
    /// builders, including separated lists. Defaults to true. Explicit
    /// IndexedSemantics and a custom delegate's policy are unchanged.
    #[must_use]
    pub fn add_semantic_indexes(mut self, enabled: bool) -> Self {
        self.add_semantic_indexes = enabled;
        self
    }

    /// Wraps every materialized item (and separator) in a repaint boundary.
    /// Defaults to false to keep the shared-layer path for simple rows.
    /// For [`ListView::custom`], set this policy on its delegate instead.
    #[must_use]
    pub fn add_repaint_boundaries(mut self, enabled: bool) -> Self {
        self.add_repaint_boundaries = enabled;
        self
    }

    /// Lets `items` scroll to an item by its index, start at one, and report
    /// the items on screen. Works beside [`controller`](Self::controller).
    #[must_use]
    pub fn item_controller(mut self, items: &ItemScrollController) -> Self {
        self.item_controller = Some(items.clone());
        self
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

    /// Sets inner padding.
    #[must_use]
    pub fn padding(mut self, padding: EdgeInsets) -> Self {
        self.padding = Some(padding);
        self
    }

    /// Sets scroll direction.
    #[must_use]
    pub fn scroll_direction(mut self, direction: Axis) -> Self {
        self.scroll_direction = direction;
        self
    }

    /// Returns the configured scroll axis.
    #[must_use]
    pub fn get_scroll_direction(&self) -> Axis {
        self.scroll_direction
    }

    /// Sets reverse scrolling.
    #[must_use]
    pub fn reverse(mut self, reverse: bool) -> Self {
        self.reverse = reverse;
        self
    }

    /// Sets whether the list sizes itself to its contents instead of
    /// requiring a bounded viewport extent.
    #[must_use]
    pub fn shrink_wrap(mut self, shrink_wrap: bool) -> Self {
        self.shrink_wrap = shrink_wrap;
        self
    }

    /// Sets cache extent in logical pixels.
    #[must_use]
    pub fn cache_extent(mut self, cache_extent: f32) -> Self {
        self.cache_extent = Some(ScrollCacheExtent::pixels(finite_non_negative(cache_extent)));
        self
    }

    /// Offscreen cache on each side, in logical pixels or viewport lengths.
    #[must_use]
    pub fn scroll_cache_extent(mut self, extent: ScrollCacheExtent) -> Self {
        self.cache_extent = Some(extent);
        self
    }

    /// Typed cache policy, including the default 250 logical pixels.
    #[must_use]
    pub fn effective_scroll_cache_extent(&self) -> ScrollCacheExtent {
        self.cache_extent
            .unwrap_or(ScrollCacheExtent::pixels(DEFAULT_SLIVER_CACHE_EXTENT))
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

    /// Persists this list's scroll offset in the nearest restoration scope.
    #[must_use]
    pub fn restoration_id(mut self, id: impl Into<String>) -> Self {
        self.restoration_id = incular_core::RestorationKey::new(id).ok();
        self
    }

    /// Overrides the number of logical items announced by accessibility.
    /// A custom delegate does not announce a total unless it is supplied here.
    ///
    /// The count cannot be negative.
    /// ```compile_fail
    /// use incular_widgets::{ListView, SizedBox};
    /// let _ = ListView::builder(1, |_| SizedBox::new()).semantic_child_count(-1);
    /// ```
    #[must_use]
    pub fn semantic_child_count(mut self, count: usize) -> Self {
        self.semantic_child_count = Some(count);
        self.assert_valid_semantic_child_count();
        self
    }

    fn assert_valid_semantic_child_count(&self) {
        if let Some(count) = self.semantic_child_count {
            let bound = match &self.strategy {
                None => Some(self.children.len()),
                Some(ListViewStrategy::Children(children)) => Some(children.len()),
                Some(ListViewStrategy::Custom(_)) => None,
                Some(ListViewStrategy::Builder {
                    item_count,
                    unbounded,
                    separated,
                    ..
                }) => (!unbounded).then_some(if *separated {
                    item_count.div_ceil(2)
                } else {
                    *item_count
                }),
            };
            debug_assert!(
                bound.is_none_or(|bound| count <= bound),
                "semanticChildCount cannot exceed itemCount",
            );
        }
    }

    #[track_caller]
    fn assert_exclusive_extent(allowed: bool) {
        debug_assert!(
            allowed,
            "only one of itemExtent, prototypeItem, and itemExtentBuilder may be provided"
        );
    }

    /// Sets fixed item extent.
    #[must_use]
    #[track_caller]
    pub fn item_extent(mut self, extent: f32) -> Self {
        Self::assert_exclusive_extent(
            self.prototype_item.is_none() && self.item_extent_builder.is_none(),
        );
        self.item_extent = extent.is_finite().then_some(extent.max(0.));
        self.item_extent_builder = None;
        self.prototype_item = None;
        self
    }

    /// Sets a prototype child item for measuring extent.
    #[must_use]
    #[track_caller]
    pub fn prototype_item(mut self, prototype: impl Into<Widget>) -> Self {
        Self::assert_exclusive_extent(
            self.item_extent.is_none() && self.item_extent_builder.is_none(),
        );
        self.prototype_item = Some(prototype.into());
        self.item_extent = None;
        self.item_extent_builder = None;
        self
    }

    /// Sets the extent of each child using the same index as the item
    /// builder. The measured index remains internal to the retained sliver.
    #[must_use]
    #[track_caller]
    pub fn item_extent_builder(mut self, builder: impl Fn(usize) -> f32 + 'static) -> Self {
        Self::assert_exclusive_extent(self.item_extent.is_none() && self.prototype_item.is_none());
        self.item_extent_builder = Some(ListItemExtentBuilder::Indexed(Rc::new(builder)));
        self.item_extent = None;
        self.prototype_item = None;
        self
    }

    /// Computes explicit extents using the live sliver dimensions. Returning
    /// `None` ends the list at that index. The extent prefix is recomputed when
    /// those dimensions change, but widgets are still built only in cache.
    #[must_use]
    #[track_caller]
    pub fn item_extent_builder_with_dimensions(
        mut self,
        builder: impl Fn(usize, incular_scroll::SliverLayoutDimensions) -> Option<f32> + 'static,
    ) -> Self {
        Self::assert_exclusive_extent(self.item_extent.is_none() && self.prototype_item.is_none());
        self.item_extent_builder = Some(ListItemExtentBuilder::WithDimensions(Rc::new(builder)));
        self.item_extent = None;
        self.prototype_item = None;
        self
    }
}

impl From<ListView> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(mut value: ListView) -> Self {
        value.assert_valid_semantic_child_count();
        let always_scrollable = value.physics.is_none()
            && uses_primary_scrollability(
                value.controller.is_some(),
                value.primary,
                value.scroll_direction,
            );
        let primary = PrimaryScrollSelection::for_view(value.controller.is_some(), value.primary);
        let controller =
            scroll_view_controller(&mut value.controller, value.primary, value.scroll_direction);
        let key = value.page_storage_key.take();
        let restoration_id = value.restoration_id.take();
        let increment_calculator = value.increment_calculator.take();
        let inherit = value.physics.is_none().then_some(InheritedPhysics::Scroll);
        let mut viewport = list_view_widget(value)
            .with_scroll_increment_calculator(increment_calculator)
            .with_sliver_primary_selection(primary)
            .with_sliver_default_scrollability(always_scrollable)
            .with_sliver_restoration_id(restoration_id);
        if let WidgetKind::SliverViewport { config } = viewport.kind_mut() {
            // A ListView keeps its mounted ScrollPosition when a new
            // controller is attached, unless an explicit storage key
            // requests a different saved position.
            let config = Rc::make_mut(config);
            config.preserve_scroll_position_on_rebuild = key.is_none();
            config.start_fresh_scroll_position = true;
        }
        let viewport =
            inherit_physics(viewport, inherit).written_as("ListView", crate::CreationSite::here());
        keep_scroll_offset(viewport, &controller, key)
    }
}
fn list_view_widget(value: ListView) -> Widget {
    let controller = value.controller.unwrap_or_default();
    let automatic = value.add_automatic_keep_alives;
    let semantic_indexes = value.add_semantic_indexes;
    let repaint_boundaries = value.add_repaint_boundaries;
    let item_extent = value.item_extent;
    let item_extent_builder = value.item_extent_builder;
    let prototype_item = value.prototype_item;
    let strategy = value
        .strategy
        .unwrap_or_else(|| ListViewStrategy::Children(value.children));
    let layout_observer = match &strategy {
        ListViewStrategy::Custom(delegate) => Some(delegate.clone()),
        _ => None,
    };
    let separated = matches!(
        &strategy,
        ListViewStrategy::Builder {
            separated: true,
            ..
        }
    );
    let unbounded = matches!(
        &strategy,
        ListViewStrategy::Builder {
            unbounded: true,
            ..
        }
    );
    let mut sliver: Box<dyn RenderSliver> = match strategy {
        ListViewStrategy::Children(children) => {
            // A plain static ListView remains a variable sliver even if
            // its declared sizes happen to be uniform in this build. Unlike
            // itemExtent, those row sizes can change above a retained window.
            let auto_seed =
                item_extent.is_none() && item_extent_builder.is_none() && prototype_item.is_none();
            let axis = value.scroll_direction;
            let known_index = if auto_seed && !children.is_empty() {
                if let Some(uniform) = uniform_explicit_item_extent(&children, axis) {
                    Some(MeasuredExtentIndex::new(children.len(), uniform))
                } else if children
                    .iter()
                    .all(|item| exact_explicit_extent(item, axis).is_some())
                {
                    Some(MeasuredExtentIndex::with_estimates(
                        children.len(),
                        DEFAULT_LAZY_ITEM_EXTENT,
                        |index| {
                            exact_explicit_extent(&children[index], axis)
                                .expect("fully seeded list")
                        },
                    ))
                } else {
                    None
                }
            } else {
                None
            };
            let children = Rc::new(children);
            // Mixed rows can still seed their known sizes without measuring
            // callbacks, but retain their ordinary lazy measurement protocol.
            let item_extent_builder = if auto_seed
                && known_index.is_none()
                && children
                    .iter()
                    .any(|row| exact_explicit_extent(row, axis).is_some())
            {
                let rows = children.clone();
                Some(ListItemExtentBuilder::Indexed(Rc::new(move |index| {
                    exact_explicit_extent(&rows[index], axis).unwrap_or(f32::NAN)
                })))
            } else {
                item_extent_builder
            };
            let find_child_index: FindChildIndex = {
                let children = children.clone();
                let lookup = std::cell::OnceCell::new();
                Rc::new(move |key| {
                    let index = lookup.get_or_init(|| {
                        children
                            .iter()
                            .enumerate()
                            .filter_map(|(index, widget)| Some((widget.key()?.clone(), index)))
                            .collect::<HashMap<_, _>>()
                    });
                    index.get(key).copied()
                })
            };
            let item_count = children.len();
            let builder: Rc<dyn Fn(usize) -> Widget> = if repaint_boundaries {
                Rc::new(move |index| {
                    super::child_delegates::with_row_repaint_boundary(children[index].clone())
                })
            } else {
                Rc::new(move |index| children[index].clone())
            };
            let builder = automatic_keep_alive_builder(builder, automatic);
            let builder = if semantic_indexes {
                builder
            } else {
                Rc::new(move |index| builder(index).without_sliver_collection_index())
            };
            let lookup = Some(ListIndexLookup {
                index: find_child_index,
                include_active: false,
            });
            if let Some(index) = known_index {
                let mut sliver = VariableExtentRenderSliver::new(index, builder);
                sliver.find_child_index = lookup;
                sliver.known_static_bias = Some(0.);
                Box::new(sliver)
            } else {
                build_list_render_sliver(
                    Some(item_count),
                    LazyBoxBuilder::Required(builder),
                    item_extent,
                    item_extent_builder,
                    prototype_item,
                    false,
                    lookup,
                )
            }
        }
        ListViewStrategy::Custom(delegate) => {
            // A count hint can be absent, and an actual missing child can
            // end the list before an app-supplied count. Neither requires
            // invoking the delegate before the viewport lays out.
            let find_child_index: Option<FindChildIndex> = value.find_child_index.or_else(|| {
                delegate.can_find_index_by_key().then(|| {
                    let delegate = delegate.clone();
                    Rc::new(move |key: &WidgetKey| delegate.find_index_by_key(key))
                        as FindChildIndex
                })
            });
            let (item_count, builder) = lazy_delegate_builder(delegate);
            build_list_render_sliver(
                item_count,
                builder.with_automatic_keep_alive(automatic),
                item_extent,
                item_extent_builder,
                prototype_item,
                false,
                find_child_index.map(|index| ListIndexLookup {
                    index,
                    include_active: true,
                }),
            )
        }
        ListViewStrategy::Builder {
            item_count,
            unbounded,
            builder,
            separated,
        } => build_list_render_sliver(
            (!unbounded).then_some(item_count),
            builder
                .recover_child_errors(separated)
                .with_repaint_boundaries(repaint_boundaries)
                .with_automatic_keep_alive(automatic)
                .with_automatic_semantic_indexes(semantic_indexes),
            item_extent,
            item_extent_builder,
            prototype_item,
            separated,
            value.find_child_index.map(|index| ListIndexLookup {
                index,
                include_active: true,
            }),
        ),
    };

    if let Some(items) = value.item_controller {
        sliver = super::item_scroll::ItemRenderSliver::wrap(
            items,
            if separated { 2 } else { 1 },
            sliver,
        );
    }
    let implicit_media_padding = value.padding.is_none();
    sliver = Box::new(PaddingRenderSliver {
        inner: RefCell::new(sliver),
        padding: value.padding.unwrap_or(EdgeInsets::ZERO).into(),
        safe_padding: implicit_media_padding.then(|| super::layout::SliverSafePadding {
            minimum: EdgeInsets::ZERO,
            edges: MediaAxisPadding::edges(value.scroll_direction),
            preserve_view_padding: true,
            geometry_only: true,
        }),
        resolved_main_axis: None,
        #[cfg(debug_assertions)]
        debug_padding: None,
    });
    let semantic_child_count = value.semantic_child_count.or_else(|| {
        if unbounded || layout_observer.is_some() {
            None
        } else {
            sliver
                .child_count()
                .map(|slots| if separated { slots.div_ceil(2) } else { slots })
        }
    });
    single_sliver_viewport_with_options(
        SliverViewportOptions {
            controller,
            axis: value.scroll_direction,
            reverse: value.reverse,
            physics: value.physics.unwrap_or_default(),
            cache_extent: DEFAULT_SLIVER_CACHE_EXTENT,
            clip_behavior: value.clip_behavior,
            drag_start_behavior: value.drag_start_behavior,
            hit_test_behavior: value.hit_test_behavior,
            shrink_wrap: value.shrink_wrap,
        },
        sliver,
    )
    .with_sliver_cache_extent(
        value
            .cache_extent
            .unwrap_or(ScrollCacheExtent::pixels(DEFAULT_SLIVER_CACHE_EXTENT)),
    )
    .with_sliver_keyboard_dismissal(value.keyboard_dismiss_behavior)
    .with_ambient_sliver_axis()
    .with_sliver_child_layout_observer(layout_observer)
    .with_ambient_sliver_media_padding(implicit_media_padding)
    .with_sliver_semantic_child_count(semantic_child_count)
    .with_sliver_separated_semantics(separated)
}

pub(super) fn exact_explicit_extent(item: &Widget, axis: Axis) -> Option<f32> {
    let value = match item.kind() {
        WidgetKind::Box { size, .. } => axis.main_extent(*size),
        WidgetKind::Constrained { constraints, .. } => {
            // Live extents are measured, never frozen into a list hint.
            if constraints.source().is_some() {
                return None;
            }
            let constraints = constraints.current();
            let (min, max) = match axis {
                Axis::Vertical => (constraints.min_height(), constraints.max_height()),
                Axis::Horizontal => (constraints.min_width(), constraints.max_width()),
            };
            if min != max {
                return None;
            }
            min
        }
        // Both render objects pass the incoming size constraints through
        // to their child. Gesture wrapping must not hide a declared extent.
        WidgetKind::Colored {
            child: Some(child), ..
        }
        | WidgetKind::Gesture { child, .. } => exact_explicit_extent(child, axis)?,
        _ => return None,
    };
    (value.is_finite() && value > 0.).then_some(value)
}

fn uniform_explicit_item_extent(children: &[Widget], axis: Axis) -> Option<f32> {
    let first = exact_explicit_extent(children.first()?, axis)?;
    children[1..]
        .iter()
        .all(|item| exact_explicit_extent(item, axis) == Some(first))
        .then_some(first)
}

fn build_list_render_sliver(
    count: Option<usize>,
    builder: LazyBoxBuilder,
    item_extent: Option<f32>,
    item_extent_builder: Option<ListItemExtentBuilder>,
    prototype_item: Option<Widget>,
    alternating_slots: bool,
    find_child_index: Option<ListIndexLookup>,
) -> Box<dyn RenderSliver> {
    let item_count = count.unwrap_or(SliverChildId::MAX_LAZY_SLOTS);
    let open_end = count.is_none().then_some(0);
    let required_open = count.is_none() && matches!(builder, LazyBoxBuilder::Required(_));
    if let Some(extent) = item_extent {
        let mut sliver = FixedExtentRenderSliver::from_builder(item_count, extent, builder);
        sliver.required_cache_window = required_open.then(Default::default);
        sliver.find_child_index = find_child_index;
        sliver.open_end_lower_bound = open_end;
        return Box::new(sliver);
    }
    if let Some(prototype) = prototype_item {
        let mut sliver =
            FixedExtentRenderSliver::from_prototype_builder(item_count, prototype, builder);
        sliver.find_child_index = find_child_index;
        sliver.open_end_lower_bound = open_end;
        return Box::new(sliver);
    }
    let sample_scroll_extent = item_extent_builder.is_none();
    let index = match item_extent_builder {
        Some(ListItemExtentBuilder::WithDimensions(extents)) => {
            let mut sliver =
                super::layout::LayoutExtentRenderSliver::from_builder(item_count, extents, builder);
            sliver.find_child_index = find_child_index;
            return Box::new(sliver);
        }
        Some(ListItemExtentBuilder::Indexed(extent_builder)) if count.is_none() => {
            let extents = Rc::new(move |index, _| Some(extent_builder(index)));
            let mut sliver =
                super::layout::LayoutExtentRenderSliver::from_builder(item_count, extents, builder);
            sliver.find_child_index = find_child_index;
            return Box::new(sliver);
        }
        Some(ListItemExtentBuilder::Indexed(extent_builder)) => {
            MeasuredExtentIndex::with_estimates(
                item_count,
                DEFAULT_LAZY_ITEM_EXTENT,
                move |index| extent_builder(index),
            )
        }
        None if count.is_none() => {
            MeasuredExtentIndex::new_sparse(item_count, DEFAULT_LAZY_ITEM_EXTENT)
        }
        None => MeasuredExtentIndex::new(item_count, DEFAULT_LAZY_ITEM_EXTENT),
    };
    let mut sliver = VariableExtentRenderSliver::from_builder(index, builder);
    sliver.find_child_index = find_child_index;
    // A ListView without supplied item extents uses the same sampled
    // range as its underlying Flutter SliverList, including for
    // accessibility. Keep explicit Incular extent indexes authoritative.
    sliver.sample_scroll_extent = sample_scroll_extent;
    sliver.required_cache_window = (required_open && !alternating_slots).then(Default::default);
    sliver.seed_uniform_placement = count.is_none();
    sliver.alternating_slots = alternating_slots;
    sliver.open_end_lower_bound = open_end;
    Box::new(sliver)
}

/// Content strategy for [`GridView`].
#[derive(Clone)]
enum GridViewStrategy {
    Count {
        delegate: SliverGridDelegate,
        children: Vec<Widget>,
    },
    Builder {
        item_count: usize,
        unbounded: bool,
        delegate: SliverGridDelegate,
        builder: LazyBoxBuilder,
        custom_delegate: bool,
    },
}

/// A first-class grid descriptor with bounded virtualization.
#[derive(Clone, TypedBuilder)]
#[builder(builder_method(name = typed_builder))]
pub struct GridView {
    #[builder(default, setter(transform = |children: impl IntoIterator<Item = impl Into<Widget>>| {
        children.into_iter().map(Into::into).collect::<Vec<Widget>>()
    }))]
    children: Vec<Widget>,
    #[builder(default, setter(skip))]
    strategy: Option<GridViewStrategy>,
    #[builder(default, setter(skip))]
    find_child_index: Option<FindChildIndex>,
    #[builder(default, setter(skip))]
    masonry: Option<Masonry>,
    #[builder(default)]
    grid_delegate: SliverGridDelegate,
    #[builder(default = WidgetDefaults::DEFAULT.scroll_direction)]
    scroll_direction: Axis,
    #[builder(default = false)]
    reverse: bool,
    #[builder(default = false)]
    shrink_wrap: bool,
    #[builder(default = true)]
    add_automatic_keep_alives: bool,
    #[builder(default = true)]
    add_semantic_indexes: bool,
    #[builder(default = false)]
    add_repaint_boundaries: bool,
    #[builder(default, setter(strip_option))]
    controller: Option<ScrollController>,
    #[builder(default, setter(transform = |items: &ItemScrollController| Some(items.clone())))]
    item_controller: Option<ItemScrollController>,
    #[builder(default, setter(strip_option))]
    primary: Option<bool>,
    #[builder(default, setter(strip_option))]
    padding: Option<EdgeInsets>,
    #[builder(default, setter(strip_option, into))]
    cache_extent: Option<ScrollCacheExtent>,
    #[builder(default, setter(strip_option))]
    semantic_child_count: Option<usize>,
    #[builder(default, setter(strip_option))]
    physics: Option<ScrollPhysics>,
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
    #[builder(default, setter(transform = |id: impl Into<String>| incular_core::RestorationKey::new(id).ok()))]
    restoration_id: Option<incular_core::RestorationKey>,
}

impl Default for GridView {
    fn default() -> Self {
        Self::typed_builder().build()
    }
}

impl GridView {
    /// The explicit primary request, or None to use the inherited policy.
    #[must_use]
    pub const fn primary_setting(&self) -> Option<bool> {
        self.primary
    }

    /// Creates a grid from a Flutter-style sliver grid delegate and static
    /// children.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(
        grid_delegate: SliverGridDelegate,
        children: impl IntoIterator<Item = impl Into<Widget>>,
    ) -> Self {
        Self {
            children: crate::util::widgets(children),
            strategy: None,
            find_child_index: None,
            masonry: None,
            grid_delegate,
            scroll_direction: WidgetDefaults::DEFAULT.scroll_direction,
            reverse: false,
            shrink_wrap: false,
            add_automatic_keep_alives: true,
            add_semantic_indexes: true,
            add_repaint_boundaries: false,
            controller: None,
            item_controller: None,
            primary: None,
            padding: None,
            cache_extent: None,
            semantic_child_count: None,
            physics: None,
            clip_behavior: WidgetDefaults::DEFAULT.scroll_clip_behavior,
            keyboard_dismiss_behavior: None,
            drag_start_behavior: DragStartBehavior::Start,
            hit_test_behavior: crate::gestures::HitTestBehavior::Opaque,
            page_storage_key: None,
            restoration_id: None,
        }
    }

    /// Creates a GridView with an independent child delegate and cell layout
    /// (Flutter's `GridView.custom`).
    #[must_use]
    pub fn custom(
        grid_delegate: SliverGridDelegate,
        children_delegate: impl SliverChildDelegate + 'static,
    ) -> Self {
        let children: Rc<dyn SliverChildDelegate> = Rc::new(children_delegate);
        let lookup = lazy_grid_key_lookup(&children);
        let (count, builder) = lazy_delegate_builder(children);
        let mut view =
            Self::from_lazy_builder(count, grid_delegate, builder).add_automatic_keep_alives(false);
        if let Some(GridViewStrategy::Builder {
            custom_delegate, ..
        }) = view.strategy.as_mut()
        {
            *custom_delegate = true;
        }
        view.find_child_index = lookup;
        view
    }

    /// Creates a grid whose column count is derived from the available
    /// cross-axis extent.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn extent(
        max_cross_axis_extent: f32,
        children: impl IntoIterator<Item = impl Into<Widget>>,
    ) -> Self {
        Self::new(
            SliverGridDelegate::max_cross_axis_extent(max_cross_axis_extent),
            children,
        )
    }

    /// Creates a fixed cross-axis count grid from static children.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn count(
        cross_axis_count: usize,
        children: impl IntoIterator<Item = impl Into<Widget>>,
    ) -> Self {
        Self::new(
            SliverGridDelegate::fixed_cross_axis_count(cross_axis_count),
            children,
        )
    }

    /// Overrides the row extent (or column extent for horizontal grids)
    /// independently of the aspect ratio, including on `count` and `extent`.
    #[must_use]
    pub fn main_axis_extent(mut self, extent: f32) -> Self {
        self.active_delegate().set_main_axis_extent(extent);
        self
    }

    /// Sets the same gap between rows and between columns.
    #[must_use]
    pub fn spacing(mut self, spacing: f32) -> Self {
        let delegate = self.active_delegate();
        *delegate = delegate
            .clone()
            .main_axis_spacing(spacing)
            .cross_axis_spacing(spacing);
        self
    }

    /// Sets the width of a cell divided by its height, 1 by default.
    #[must_use]
    pub fn child_aspect_ratio(mut self, ratio: f32) -> Self {
        let delegate = self.active_delegate();
        *delegate = delegate.clone().child_aspect_ratio(ratio);
        self
    }

    /// The delegate that lays the cells out, whichever constructor made it.
    fn active_delegate(&mut self) -> &mut SliverGridDelegate {
        match self.strategy.as_mut() {
            Some(
                GridViewStrategy::Count { delegate, .. }
                | GridViewStrategy::Builder { delegate, .. },
            ) => delegate,
            None => &mut self.grid_delegate,
        }
    }

    /// Gives each tile its natural height instead of one height per row: the
    /// next tile goes to the column that ends first, like photos on a pin
    /// board. The grid delegate still sets the columns and the spacing, and
    /// its tile size is the estimate for tiles nobody has seen yet.
    ///
    /// Only tiles near the viewport are built. After a jump over tiles that
    /// were never measured, those at the start of the grid may change columns
    /// once when they come into view. [`masonry_extents`](Self::masonry_extents)
    /// avoids that.
    #[must_use]
    pub fn masonry(mut self) -> Self {
        self.masonry = Some(Masonry::default());
        self
    }

    /// A [`masonry`](Self::masonry) grid whose tile heights are known before
    /// they are built, as for photos: `extent` returns the height of a tile
    /// from its index and width. Tiles get exactly that height and nothing is
    /// measured. In a horizontal grid, the two change places.
    #[must_use]
    pub fn masonry_extents(mut self, extent: impl Fn(usize, f32) -> f32 + 'static) -> Self {
        self.masonry = Some(Masonry::with_extents(extent));
        self
    }

    /// Creates a lazily virtualized grid with a row-major builder and a
    /// Flutter-style sliver grid delegate. Optional children end the grid
    /// at the first missing item.
    #[must_use]
    pub fn builder<W>(
        item_count: usize,
        grid_delegate: SliverGridDelegate,
        builder: impl Fn(usize) -> W + 'static,
    ) -> Self
    where
        W: ScrollItemBuilderResult + 'static,
    {
        Self::from_lazy_builder(
            Some(item_count),
            grid_delegate,
            LazyBoxBuilder::from_items(builder).recover_child_errors(false),
        )
    }

    fn from_lazy_builder(
        item_count: Option<usize>,
        grid_delegate: SliverGridDelegate,
        builder: LazyBoxBuilder,
    ) -> Self {
        Self {
            children: Vec::new(),
            strategy: Some(GridViewStrategy::Builder {
                item_count: item_count.unwrap_or(SliverChildId::MAX_LAZY_SLOTS),
                unbounded: item_count.is_none(),
                delegate: grid_delegate,
                builder,
                custom_delegate: false,
            }),
            find_child_index: None,
            masonry: None,
            grid_delegate: SliverGridDelegate::default(),
            scroll_direction: WidgetDefaults::DEFAULT.scroll_direction,
            reverse: false,
            shrink_wrap: false,
            add_automatic_keep_alives: true,
            add_semantic_indexes: true,
            add_repaint_boundaries: false,
            controller: None,
            item_controller: None,
            primary: None,
            padding: None,
            cache_extent: None,
            semantic_child_count: None,
            physics: None,
            clip_behavior: WidgetDefaults::DEFAULT.scroll_clip_behavior,
            keyboard_dismiss_behavior: None,
            drag_start_behavior: DragStartBehavior::Start,
            hit_test_behavior: crate::gestures::HitTestBehavior::Opaque,
            page_storage_key: None,
            restoration_id: None,
        }
    }

    /// Attaches a scroll controller.
    /// Creates a lazy grid without an app-supplied count, like Flutter's
    /// `GridView.builder(itemCount: null)`. Return `None` to terminate the
    /// contiguous tile sequence. A distant seek does not build every tile
    /// before the requested position. Shrink-wrapping an unbounded main
    /// axis requires a builder that terminates.
    #[must_use]
    pub fn builder_unbounded<W>(
        grid_delegate: SliverGridDelegate,
        builder: impl Fn(usize) -> W + 'static,
    ) -> Self
    where
        W: ScrollItemBuilderResult + 'static,
    {
        // The retained sliver identifies rows with a scoped 32-bit leaf ID.
        Self::from_lazy_builder(
            None,
            grid_delegate,
            LazyBoxBuilder::from_items(builder).recover_child_errors(false),
        )
    }

    /// Looks up the new index of a keyed tile when the grid delegate changes.
    /// Supplying this callback lets kept-alive tiles follow their keys across
    /// rows even when neither the old nor new slot is visible.
    #[must_use]
    pub fn find_child_index_callback(
        mut self,
        callback: impl Fn(&WidgetKey) -> Option<usize> + 'static,
    ) -> Self {
        self.find_child_index = Some(Rc::new(callback));
        self
    }

    /// Lets `items` scroll to an item by its index, start at one, and report
    /// the items on screen. Works beside [`controller`](Self::controller).
    #[must_use]
    pub fn item_controller(mut self, items: &ItemScrollController) -> Self {
        self.item_controller = Some(items.clone());
        self
    }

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

    /// Whether the delegate installs an automatic keep-alive listener
    /// around each materialized item. Defaults to true.
    #[must_use]
    pub fn add_automatic_keep_alives(mut self, enabled: bool) -> Self {
        self.add_automatic_keep_alives = enabled;
        self
    }

    /// Controls automatic tile indexes in built-in grids. Defaults to true.
    /// Explicit IndexedSemantics annotations still supply their own indexes.
    #[must_use]
    pub fn add_semantic_indexes(mut self, enabled: bool) -> Self {
        self.add_semantic_indexes = enabled;
        self
    }

    /// Gives each built-in tile its own retained paint layer. Like ListView,
    /// the native default shares layers; custom delegates control themselves.
    #[must_use]
    pub fn add_repaint_boundaries(mut self, enabled: bool) -> Self {
        self.add_repaint_boundaries = enabled;
        self
    }

    /// Overrides the count published on the accessibility scroll owner.
    /// Built-in views default to their declared tile count; custom views
    /// omit the count unless the caller supplies one.
    #[must_use]
    pub fn semantic_child_count(mut self, count: usize) -> Self {
        self.semantic_child_count = Some(count);
        self
    }

    /// Sets inner padding.
    #[must_use]
    pub fn padding(mut self, padding: EdgeInsets) -> Self {
        self.padding = Some(padding);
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

    /// Sets the sliver grid delegate for a static-child grid.
    #[must_use]
    pub fn grid_delegate(mut self, delegate: SliverGridDelegate) -> Self {
        self.grid_delegate = delegate;
        self
    }

    /// Sets whether the grid sizes itself to its contents.
    #[must_use]
    pub fn shrink_wrap(mut self, shrink_wrap: bool) -> Self {
        self.shrink_wrap = shrink_wrap;
        self
    }

    /// Sets the lazy child cache in logical pixels.
    #[must_use]
    pub fn cache_extent(mut self, cache_extent: f32) -> Self {
        self.cache_extent = Some(ScrollCacheExtent::pixels(finite_non_negative(cache_extent)));
        self
    }

    /// Offscreen cache on each side, in logical pixels or viewport lengths.
    #[must_use]
    pub fn scroll_cache_extent(mut self, extent: ScrollCacheExtent) -> Self {
        self.cache_extent = Some(extent);
        self
    }

    /// Typed cache policy, including the default 250 logical pixels.
    #[must_use]
    pub fn effective_scroll_cache_extent(&self) -> ScrollCacheExtent {
        self.cache_extent
            .unwrap_or(ScrollCacheExtent::pixels(DEFAULT_SLIVER_CACHE_EXTENT))
    }

    /// Sets scroll physics for the retained grid viewport.
    #[must_use]
    pub fn physics(mut self, physics: ScrollPhysics) -> Self {
        self.physics = Some(physics);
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

    /// Persists this grid's scroll offset in the nearest restoration scope.
    #[must_use]
    pub fn restoration_id(mut self, id: impl Into<String>) -> Self {
        self.restoration_id = incular_core::RestorationKey::new(id).ok();
        self
    }

    #[must_use]
    pub fn get_scroll_direction(&self) -> Axis {
        self.scroll_direction
    }

    #[must_use]
    pub fn is_reverse(&self) -> bool {
        self.reverse
    }
}

impl From<GridView> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(mut value: GridView) -> Self {
        let explicit_controller = value.controller.is_some();
        let always_scrollable = value.physics.is_none()
            && uses_primary_scrollability(
                explicit_controller,
                value.primary,
                value.scroll_direction,
            );
        let primary = PrimaryScrollSelection::for_view(explicit_controller, value.primary);
        let key = value.page_storage_key.take();
        let inherit = value.physics.is_none().then_some(InheritedPhysics::Scroll);
        // A shared widget description (including a Hero shuttle's child)
        // can be mounted in two places. Only explicit controllers are
        // shared; each implicit viewport owns its fallback position.
        Widget::with_mounted_value(
            std::cell::OnceCell::<ScrollController>::new,
            move |fallback, context| {
                let mut grid = value.clone();
                let controller = if grid.controller.is_some() {
                    scroll_view_controller(
                        &mut grid.controller,
                        grid.primary,
                        grid.scroll_direction,
                    )
                } else {
                    let controller = fallback
                        .get_or_init(ScrollController::new)
                        .clone()
                        .with_nested_scope_participation(
                            grid.scroll_direction == Axis::Vertical && grid.primary != Some(false),
                        );
                    grid.controller = Some(controller.clone());
                    controller
                };
                let mut media = crate::MediaQuery::maybe_of(context);
                if grid.padding.is_none()
                    && let Some(media) = &mut media
                {
                    let padding = media.safe_insets;
                    let horizontal = EdgeInsets {
                        top: 0.,
                        bottom: 0.,
                        ..padding
                    };
                    let vertical = EdgeInsets {
                        left: 0.,
                        right: 0.,
                        ..padding
                    };
                    // Flutter BoxScrollView consumes only its scroll axis.
                    // Descendants retain cross-axis padding and other fields.
                    let (applied, leftover) = match grid.scroll_direction {
                        Axis::Vertical => (vertical, horizontal),
                        Axis::Horizontal => (horizontal, vertical),
                    };
                    grid.padding = Some(applied);
                    media.safe_insets = leftover;
                }
                let restoration_id = grid.restoration_id.take();
                let viewport = keep_scroll_offset(
                    inherit_physics(
                        grid_view_widget(grid)
                            .with_sliver_primary_selection(primary)
                            .with_sliver_default_scrollability(always_scrollable)
                            .with_sliver_restoration_id(restoration_id),
                        inherit,
                    )
                    .written_as("GridView", crate::CreationSite::default()),
                    &controller,
                    key.clone(),
                );
                if let Some(media) = media {
                    crate::MediaQuery::new(media, viewport).into()
                } else {
                    viewport
                }
            },
        )
        .written_as("GridView", crate::CreationSite::here())
    }
}

fn grid_view_widget(value: GridView) -> Widget {
    let controller = value.controller.unwrap_or_default();
    let automatic = value.add_automatic_keep_alives;
    let semantic_indexes = value.add_semantic_indexes;
    let repaint_boundaries = value.add_repaint_boundaries;
    let custom_delegate = matches!(
        &value.strategy,
        Some(GridViewStrategy::Builder {
            custom_delegate: true,
            ..
        })
    );
    let (item_count, unbounded, delegate, builder, explicit_children) =
        match value.strategy.unwrap_or_else(|| GridViewStrategy::Count {
            delegate: value.grid_delegate,
            children: value.children,
        }) {
            GridViewStrategy::Count { delegate, children } => {
                let children = Rc::new(children);
                let explicit_children = children.clone();
                (
                    children.len(),
                    false,
                    delegate,
                    LazyBoxBuilder::Required(Rc::new(move |index| children[index].clone()))
                        .with_automatic_keep_alive(automatic)
                        .with_repaint_boundaries(repaint_boundaries)
                        .with_automatic_semantic_indexes(semantic_indexes),
                    Some(explicit_children),
                )
            }
            GridViewStrategy::Builder {
                item_count,
                unbounded,
                delegate,
                builder,
                custom_delegate,
            } => (
                item_count,
                unbounded,
                delegate,
                builder
                    .with_automatic_keep_alive(automatic)
                    .with_repaint_boundaries(repaint_boundaries && !custom_delegate)
                    .with_automatic_semantic_indexes(semantic_indexes || custom_delegate),
                None,
            ),
        };
    let find_child_index = value.find_child_index.map(|index| ListIndexLookup {
        index,
        include_active: true,
    });
    let mut sliver: Box<dyn RenderSliver> = if let Some(masonry) = value.masonry {
        Box::new(MasonryRenderSliver::new(
            item_count,
            unbounded,
            delegate,
            masonry,
            builder,
            find_child_index,
        ))
    } else {
        let mut grid =
            GridRenderSliver::from_builder(item_count, delegate, builder, value.scroll_direction);
        grid.explicit_children = explicit_children;
        grid.open_end_lower_bound = unbounded.then_some(0);
        grid.layout_keyed_tiles = find_child_index.is_some();
        grid.find_child_index = find_child_index;
        Box::new(grid)
    };
    if let Some(items) = value.item_controller {
        sliver = super::item_scroll::ItemRenderSliver::wrap(items, 1, sliver);
    }

    if let Some(padding) = value.padding {
        sliver = Box::new(PaddingRenderSliver {
            inner: RefCell::new(sliver),
            padding: padding.into(),
            safe_padding: None,
            resolved_main_axis: None,
            #[cfg(debug_assertions)]
            debug_padding: None,
        });
    }
    let semantic_child_count = value.semantic_child_count.or_else(|| {
        if custom_delegate {
            None
        } else {
            sliver.child_count()
        }
    });
    single_sliver_viewport_with_options(
        SliverViewportOptions {
            controller,
            axis: value.scroll_direction,
            reverse: value.reverse,
            physics: value.physics.unwrap_or_default(),
            cache_extent: DEFAULT_SLIVER_CACHE_EXTENT,
            clip_behavior: value.clip_behavior,
            drag_start_behavior: value.drag_start_behavior,
            hit_test_behavior: value.hit_test_behavior,
            shrink_wrap: value.shrink_wrap,
        },
        sliver,
    )
    .with_sliver_cache_extent(
        value
            .cache_extent
            .unwrap_or(ScrollCacheExtent::pixels(DEFAULT_SLIVER_CACHE_EXTENT)),
    )
    .with_sliver_keyboard_dismissal(value.keyboard_dismiss_behavior)
    .with_ambient_sliver_axis()
    .with_sliver_semantic_child_count(semantic_child_count)
}

/// Failure to address a single PageView through its controller.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PageControllerError {
    #[error("PageController is not attached to a PageView.")]
    NoAttachedPageView,
    #[error("Multiple PageViews are attached to the same PageController.")]
    MultipleAttachedPageViews,
}

/// A page read requires exactly one live PageView.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PageReadError {
    #[error("PageController.page cannot be accessed before a PageView is built with it.")]
    NoAttachedPageView,
    #[error(
        "The page property cannot be read when multiple PageViews are attached to the same PageController."
    )]
    MultipleAttachedPageViews,
}

/// Controller for paged views (Flutter `PageController`).
///
/// Multiple views may attach, each with its own retained position. Page
/// reads and commands require exactly one live position. The legacy
/// deref remains the original position handle; use [`Self::positions`]
/// to address multiple positions independently.
#[derive(Clone)]
pub struct PageController {
    scroll: ScrollController,
    positions: Rc<RefCell<Vec<Weak<ScrollController>>>>,
    initial_page: usize,
    /// `None` leaves the view's own `viewport_fraction` in effect.
    viewport_fraction: Option<f32>,
    /// Flutter `_lastReportedPage`: the page last given to `on_page_changed`,
    /// starting at the initial page so mounting never reports a change.
    last_reported_page: Rc<std::cell::Cell<usize>>,
}

impl std::ops::Deref for PageController {
    type Target = ScrollController;

    fn deref(&self) -> &ScrollController {
        &self.scroll
    }
}

impl From<ScrollController> for PageController {
    fn from(scroll: ScrollController) -> Self {
        Self::from_scroll(scroll)
    }
}

impl Default for PageController {
    fn default() -> Self {
        Self::from_scroll(ScrollController::default())
    }
}

impl std::fmt::Debug for PageController {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PageController")
            .field("scroll", &self.scroll)
            .field("initial_page", &self.initial_page)
            .field("viewport_fraction", &self.viewport_fraction)
            .finish()
    }
}

impl PartialEq for PageController {
    fn eq(&self, other: &Self) -> bool {
        self.scroll == other.scroll
    }
}

impl PageController {
    /// Creates a page controller starting at page zero.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a page controller that restores its page, if present.
    #[must_use]
    pub fn restored(
        scope: incular_core::RestorationScope,
        key: incular_core::RestorationKey,
    ) -> Self {
        Self::from_scroll(ScrollController::restored(scope, key))
    }

    fn from_scroll(scroll: ScrollController) -> Self {
        Self {
            scroll,
            positions: Rc::new(RefCell::new(Vec::new())),
            initial_page: 0,
            viewport_fraction: None,
            last_reported_page: Rc::new(std::cell::Cell::new(0)),
        }
    }

    /// Returns the sole attached scroll position when there is one,
    /// or the original position handle otherwise.
    #[must_use]
    pub fn scroll_controller(&self) -> ScrollController {
        self.try_page_position()
            .unwrap_or_else(|_| self.scroll.clone())
    }

    fn mount_position(&self) -> Rc<ScrollController> {
        let mut positions = self.positions.borrow_mut();
        positions.retain(|position| position.strong_count() > 0);
        let primary_reserved = self.scroll.has_page_client()
            || positions
                .iter()
                .filter_map(Weak::upgrade)
                .any(|position| *position == self.scroll);
        let scroll = if primary_reserved {
            self.scroll.fork_page_position()
        } else {
            self.scroll.clone()
        };
        let position = Rc::new(scroll);
        positions.push(Rc::downgrade(&position));
        position
    }

    fn for_each_page_position(&self, mut visit: impl FnMut(&ScrollController)) {
        let mut primary_registered = false;
        for position in self.positions.borrow().iter().filter_map(Weak::upgrade) {
            if position.has_page_client() {
                primary_registered |= *position == self.scroll;
                visit(&position);
            }
        }
        // A low-level PageView may have received the legacy raw position
        // through a separately constructed PageController adapter.
        if !primary_registered && self.scroll.has_page_client() {
            visit(&self.scroll);
        }
    }

    /// Returns each live PageView position, independent of the others.
    #[must_use]
    pub fn positions(&self) -> Vec<ScrollController> {
        let mut positions = Vec::new();
        self.for_each_page_position(|position| positions.push(position.clone()));
        positions
    }

    /// Whether any PageView is currently attached to this controller.
    #[must_use]
    pub fn has_clients(&self) -> bool {
        let mut seen = false;
        self.for_each_page_position(|_| seen = true);
        seen
    }

    /// Returns the one live PageView position, rejecting empty and
    /// ambiguous groups without changing any position.
    pub fn try_page_position(&self) -> Result<ScrollController, PageControllerError> {
        let mut position = None;
        let mut multiple = false;
        self.for_each_page_position(|current| {
            if position.is_none() {
                position = Some(current.clone());
            } else {
                multiple = true;
            }
        });
        if multiple {
            Err(PageControllerError::MultipleAttachedPageViews)
        } else {
            position.ok_or(PageControllerError::NoAttachedPageView)
        }
    }

    /// Invokes the callback when this controller first attaches to a
    /// mounted PageView, before the fresh position has content dimensions.
    #[must_use]
    pub fn with_on_attach(mut self, callback: impl Fn(&ScrollController) + 'static) -> Self {
        self.scroll = self.scroll.with_on_attach(callback);
        self
    }

    /// Invokes the callback before a mounted PageView releases this
    /// controller. It can still inspect the position during the callback.
    #[must_use]
    pub fn with_on_detach(mut self, callback: impl Fn(&ScrollController) + 'static) -> Self {
        self.scroll = self.scroll.with_on_detach(callback);
        self
    }

    /// Flutter `PageController.initialPage`: the page the view starts on.
    #[must_use]
    pub fn with_initial_page(mut self, page: usize) -> Self {
        self.initial_page = page;
        self.last_reported_page.set(page);
        self.defer_initial_page();
        self
    }

    /// Flutter `PageController.viewportFraction`: the fraction of the
    /// viewport each page occupies. Overrides the view's own fraction.
    #[must_use]
    pub fn with_viewport_fraction(mut self, fraction: f32) -> Self {
        if fraction.is_finite() && fraction > 0. {
            self.viewport_fraction = Some(fraction);
            self.defer_initial_page();
        }
        self
    }

    /// The configured initial page.
    #[must_use]
    pub fn initial_page(&self) -> usize {
        self.initial_page
    }

    /// The viewport fraction in effect; `1.0` unless one was configured.
    #[must_use]
    pub fn viewport_fraction(&self) -> f32 {
        self.viewport_fraction.unwrap_or(1.)
    }

    /// The fraction configured on this controller, if any.
    #[must_use]
    pub(crate) fn configured_viewport_fraction(&self) -> Option<f32> {
        self.viewport_fraction
    }

    fn defer_initial_page(&self) {
        // Page zero still matters when the fraction is not one: Flutter
        // centres it by the same pad.
        if self.initial_page != 0 || self.viewport_fraction.is_some() {
            self.scroll
                .configure_initial_page(self.initial_page as f32, self.viewport_fraction());
        }
    }

    /// Flutter `PageController.page`: the fractional page of the one live
    /// position. Ambiguous, detached and unmeasured positions return `None`.
    #[must_use]
    pub fn page(&self) -> Option<f32> {
        self.try_page().ok().flatten()
    }

    /// Reads the page while distinguishing missing and ambiguous positions.
    /// A live position without usable dimensions reports `Ok(None)`.
    pub fn try_page(&self) -> Result<Option<f32>, PageReadError> {
        let position = match self.try_page_position() {
            Ok(position) => position,
            Err(error) => {
                // Preserve the initial position's reactive observation,
                // even if a build reads page before the first attachment.
                let _ = self.scroll.page_for_controller(self.viewport_fraction());
                return Err(match error {
                    PageControllerError::NoAttachedPageView => PageReadError::NoAttachedPageView,
                    PageControllerError::MultipleAttachedPageViews => {
                        PageReadError::MultipleAttachedPageViews
                    }
                });
            }
        };
        Ok(position.page_for_controller(self.viewport_fraction()))
    }

    /// Explicitly queues the initial selection for a future PageView.
    /// This Incular extension can override saved PageStorage state. The
    /// Flutter-style movement methods instead require a live attachment.
    pub fn queue_initial_page(&self, page: usize) -> bool {
        self.scroll
            .defer_page(page as f32, self.viewport_fraction())
    }

    /// Flutter `jumpToPage`: moves to `page` without animation. Returns
    /// false without changing state unless one PageView is attached. An
    /// attached position with no viewport dimensions defers the request.
    pub fn jump_to_page(&self, page: usize) -> bool {
        self.try_jump_to_page(page).unwrap_or(false)
    }

    /// Checked jump to a page on exactly one attached view.
    pub fn try_jump_to_page(&self, page: usize) -> Result<bool, PageControllerError> {
        let position = self.try_page_position()?;
        let fraction = self.position_fraction(&position);
        Ok(
            if let Some(viewport) = position.live_page_viewport_extent() {
                position.jump_to(incular_scroll::pixels_for_page(
                    page as f32,
                    viewport,
                    fraction,
                ))
            } else {
                position.defer_page(page as f32, fraction)
            },
        )
    }

    /// Flutter `animateToPage`: animates to `page` on a live PageView.
    /// Returns false without changing state when the position is ambiguous
    /// or detached. An attached
    /// position can defer the target until it has viewport dimensions.
    pub fn animate_to_page(
        &self,
        page: usize,
        duration: std::time::Duration,
        curve: incular_animation::Curve,
    ) -> bool {
        self.try_animate_to_page(page, duration, curve)
            .unwrap_or(false)
    }

    /// Checked animation to a page on exactly one attached view.
    pub fn try_animate_to_page(
        &self,
        page: usize,
        duration: std::time::Duration,
        curve: incular_animation::Curve,
    ) -> Result<bool, PageControllerError> {
        let position = self.try_page_position()?;
        let fraction = self.position_fraction(&position);
        Ok(
            if let Some(viewport) = position.live_page_viewport_extent() {
                position.animate_to(
                    incular_scroll::pixels_for_page(page as f32, viewport, fraction),
                    duration,
                    curve,
                )
            } else {
                position.defer_page(page as f32, fraction)
            },
        )
    }

    fn position_fraction(&self, position: &ScrollController) -> f32 {
        position
            .attached_physics()
            .page_geometry_fraction()
            .unwrap_or(self.viewport_fraction())
    }

    /// Flutter `nextPage`: animates to the page after the rounded current page.
    pub fn next_page(
        &self,
        duration: std::time::Duration,
        curve: incular_animation::Curve,
    ) -> bool {
        let current = self.page().unwrap_or(self.initial_page as f32).round() as usize;
        self.animate_to_page(current + 1, duration, curve)
    }

    /// Flutter `previousPage`: animates to the page before the rounded current
    /// page, stopping at page zero.
    pub fn previous_page(
        &self,
        duration: std::time::Duration,
        curve: incular_animation::Curve,
    ) -> bool {
        let current = self.page().unwrap_or(self.initial_page as f32).round() as usize;
        self.animate_to_page(current.saturating_sub(1), duration, curve)
    }

    /// Starts a page animation and returns its completion. The future
    /// resolves when the motion stops, even if it was interrupted. A
    /// detached or ambiguous controller returns `None`; a target deferred for missing
    /// dimensions completes immediately, as in Flutter.
    pub fn animate_to_page_async(
        &self,
        page: usize,
        duration: std::time::Duration,
        curve: incular_animation::Curve,
    ) -> Option<incular_scroll::ScrollAnimationCompletion> {
        let position = self.try_page_position().ok()?;
        let fraction = self.position_fraction(&position);
        Some(
            if let Some(viewport) = position.live_page_viewport_extent() {
                position.animate_to_completion(
                    incular_scroll::pixels_for_page(page as f32, viewport, fraction),
                    duration,
                    curve,
                )
            } else {
                position.defer_page(page as f32, fraction);
                incular_scroll::ScrollAnimationCompletion::ready()
            },
        )
    }

    /// Animates to the next rounded page, returning its completion.
    pub fn next_page_async(
        &self,
        duration: std::time::Duration,
        curve: incular_animation::Curve,
    ) -> Option<incular_scroll::ScrollAnimationCompletion> {
        let current = self.page().unwrap_or(self.initial_page as f32).round() as usize;
        self.animate_to_page_async(current.saturating_add(1), duration, curve)
    }

    /// Animates to the previous rounded page, returning its completion.
    pub fn previous_page_async(
        &self,
        duration: std::time::Duration,
        curve: incular_animation::Curve,
    ) -> Option<incular_scroll::ScrollAnimationCompletion> {
        let current = self.page().unwrap_or(self.initial_page as f32).round() as usize;
        self.animate_to_page_async(current.saturating_sub(1), duration, curve)
    }

    /// Reports `page` through `on_page_changed` if it differs from the page
    /// last reported. Returns the page when it changed. Framework-internal.
    #[doc(hidden)]
    pub fn take_page_change(
        &self,
        pixels: f32,
        max: f32,
        viewport: f32,
        fraction: f32,
    ) -> Option<usize> {
        let page = page_from_notification(
            incular_scroll::ScrollMetrics {
                pixels,
                max_scroll_extent: max,
                viewport_dimension: viewport,
                ..Default::default()
            },
            fraction,
        );
        if page == self.last_reported_page.get() {
            return None;
        }
        self.last_reported_page.set(page);
        Some(page)
    }
}

/// Content strategy for [`PageView`].
#[derive(Clone)]
enum PageViewStrategy {
    Children(Vec<Widget>),
    Builder {
        page_count: usize,
        unbounded: bool,
        builder: LazyBoxBuilder,
        find_child_index: Option<FindChildIndex>,
    },
}

/// A first-class paged scrollable descriptor.
#[derive(Clone, TypedBuilder)]
#[builder(builder_method(name = typed_builder))]
pub struct PageView {
    #[builder(default, setter(transform = |children: impl IntoIterator<Item = impl Into<Widget>>| {
        children.into_iter().map(Into::into).collect::<Vec<Widget>>()
    }))]
    children: Vec<Widget>,
    #[builder(default, setter(skip))]
    strategy: Option<PageViewStrategy>,
    #[builder(default, setter(skip))]
    layout_observer: Option<Rc<dyn SliverChildDelegate>>,
    #[builder(default, setter(strip_option))]
    controller: Option<PageController>,
    #[builder(default = WidgetDefaults::DEFAULT.page_scroll_direction)]
    scroll_direction: Axis,
    #[builder(default = false)]
    reverse: bool,
    #[builder(default = true)]
    page_snapping: bool,
    #[builder(default)]
    allow_implicit_scrolling: bool,
    #[builder(default, setter(strip_option))]
    scroll_cache_extent: Option<ScrollCacheExtent>,
    #[builder(default = 1.0, setter(transform = |value: f32| value.max(0.01)))]
    viewport_fraction: f32,
    /// Flutter `padEnds`: with a `viewport_fraction` below one, the first
    /// and last pages are centered. Defaults to true.
    #[builder(default = true)]
    pad_ends: bool,
    #[builder(default, setter(strip_option))]
    physics: Option<ScrollPhysics>,
    /// A local policy. Without one, PageView inherits the surrounding
    /// behavior but suppresses its own automatic scrollbar.
    #[builder(default, setter(strip_option))]
    scroll_behavior: Option<crate::ScrollBehavior>,
    /// Flutter `clipBehavior`; defaults to `Clip.hardEdge`.
    #[builder(default = WidgetDefaults::DEFAULT.scroll_clip_behavior)]
    clip_behavior: Clip,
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
    #[builder(default, setter(transform = |id: impl Into<String>| incular_core::RestorationKey::new(id).ok()))]
    restoration_id: Option<incular_core::RestorationKey>,
    /// Flutter `onPageChanged`, called with each new rounded page.
    #[builder(default, setter(skip))]
    on_page_changed: Option<Rc<dyn Fn(usize)>>,
}

impl Default for PageView {
    fn default() -> Self {
        Self::typed_builder().build()
    }
}

impl PageView {
    /// Creates a PageView from static children pages.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(children: impl IntoIterator<Item = impl Into<Widget>>) -> Self {
        Self {
            children: crate::util::widgets(children),
            strategy: None,
            layout_observer: None,
            controller: None,
            scroll_direction: WidgetDefaults::DEFAULT.page_scroll_direction,
            reverse: false,
            page_snapping: true,
            allow_implicit_scrolling: false,
            scroll_cache_extent: None,
            viewport_fraction: 1.0,
            pad_ends: true,
            physics: None,
            scroll_behavior: None,
            clip_behavior: WidgetDefaults::DEFAULT.scroll_clip_behavior,
            drag_start_behavior: DragStartBehavior::Start,
            hit_test_behavior: crate::gestures::HitTestBehavior::Opaque,
            page_storage_key: None,
            restoration_id: None,
            on_page_changed: None,
        }
    }

    /// Creates a lazily virtualized PageView. An optional page builder ends
    /// the sequence at its first missing page.
    #[must_use]
    pub fn builder<W>(page_count: usize, builder: impl Fn(usize) -> W + 'static) -> Self
    where
        W: ScrollItemBuilderResult + 'static,
    {
        Self::from_lazy_builder(
            Some(page_count),
            LazyBoxBuilder::from_items(builder).recover_child_errors(false),
        )
    }

    fn from_lazy_builder(page_count: Option<usize>, builder: LazyBoxBuilder) -> Self {
        Self {
            children: Vec::new(),
            strategy: Some(PageViewStrategy::Builder {
                page_count: page_count.unwrap_or(SliverChildId::MAX_LAZY_SLOTS),
                unbounded: page_count.is_none(),
                builder,
                find_child_index: None,
            }),
            layout_observer: None,
            controller: None,
            scroll_direction: WidgetDefaults::DEFAULT.page_scroll_direction,
            reverse: false,
            page_snapping: true,
            allow_implicit_scrolling: false,
            scroll_cache_extent: None,
            viewport_fraction: 1.0,
            pad_ends: true,
            physics: None,
            scroll_behavior: None,
            clip_behavior: WidgetDefaults::DEFAULT.scroll_clip_behavior,
            drag_start_behavior: DragStartBehavior::Start,
            hit_test_behavior: crate::gestures::HitTestBehavior::Opaque,
            page_storage_key: None,
            restoration_id: None,
            on_page_changed: None,
        }
    }

    /// Creates a page builder without an app-supplied page count.
    /// A nullable builder may end the contiguous page sequence.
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

    /// Uses a custom child delegate to build pages and retain keyed identity.
    #[must_use]
    pub fn custom(delegate: impl SliverChildDelegate + 'static) -> Self {
        let delegate: Rc<dyn SliverChildDelegate> = Rc::new(delegate);
        let (count, builder) = lazy_delegate_builder(delegate.clone());
        let mut view = Self::from_lazy_builder(count, builder);
        view.layout_observer = Some(delegate.clone());
        view.find_child_index_callback(move |key| delegate.find_index_by_key(key))
    }

    /// Resolves a previously materialized [`Widget::key`] after reordering
    /// the pages returned by [`PageView::builder`]. Return the key's new
    /// index, or `None` if it no longer exists. This lets a kept-alive
    /// page carry its state to its new index without rebuilding every item.
    /// Has no effect on a PageView constructed from static children.
    #[must_use]
    pub fn find_child_index_callback(
        mut self,
        callback: impl Fn(&WidgetKey) -> Option<usize> + 'static,
    ) -> Self {
        if let Some(PageViewStrategy::Builder {
            find_child_index, ..
        }) = &mut self.strategy
        {
            *find_child_index = Some(Rc::new(callback));
        }
        self
    }

    /// Flutter `PageView.onPageChanged`: called with the new rounded page each
    /// time it changes during a scroll update. Mounting does not report it.
    #[must_use]
    pub fn on_page_changed(mut self, callback: impl Fn(usize) + 'static) -> Self {
        self.on_page_changed = Some(Rc::new(callback));
        self
    }

    /// Attaches a PageController.
    #[must_use]
    pub fn controller(mut self, controller: impl Into<PageController>) -> Self {
        self.controller = Some(controller.into());
        self
    }

    /// Sets scroll direction.
    #[must_use]
    pub fn scroll_direction(mut self, direction: Axis) -> Self {
        self.scroll_direction = direction;
        self
    }

    /// Sets whether the page view scrolls in reverse.
    #[must_use]
    pub fn reverse(mut self, reverse: bool) -> Self {
        self.reverse = reverse;
        self
    }

    /// Sets whether page snapping is enabled.
    #[must_use]
    pub fn page_snapping(mut self, page_snapping: bool) -> Self {
        self.page_snapping = page_snapping;
        self
    }

    /// Allows implicit reveal and access to cached offscreen pages.
    #[must_use]
    pub fn allow_implicit_scrolling(mut self, allow: bool) -> Self {
        self.allow_implicit_scrolling = allow;
        self
    }

    /// Sets the amount of offscreen content cached by this view. A nonzero
    /// extent requires implicit scrolling and vice versa.
    #[must_use]
    pub fn scroll_cache_extent(mut self, extent: ScrollCacheExtent) -> Self {
        self.scroll_cache_extent = Some(extent);
        self
    }

    #[must_use]
    pub fn effective_scroll_cache_extent(&self) -> ScrollCacheExtent {
        self.scroll_cache_extent.unwrap_or_else(|| {
            ScrollCacheExtent::viewport(if self.allow_implicit_scrolling {
                1.
            } else {
                0.
            })
        })
    }

    /// Sets the fraction of the viewport occupied by each page.
    #[must_use]
    pub fn viewport_fraction(mut self, value: f32) -> Self {
        self.viewport_fraction = value.max(0.01);
        self
    }

    /// Installs the scroll physics used by the retained page viewport.
    #[must_use]
    pub fn physics(mut self, value: ScrollPhysics) -> Self {
        self.physics = Some(value);
        self
    }

    /// Overrides the policy for this PageView's own viewport. The supplied
    /// behavior may opt in to scrollbars, unlike PageView's inherited mode.
    #[must_use]
    pub fn scroll_behavior(mut self, behavior: crate::ScrollBehavior) -> Self {
        self.scroll_behavior = Some(behavior);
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

    /// Saves a logical page to the nearest restoration scope.
    #[must_use]
    pub fn restoration_id(mut self, id: impl Into<String>) -> Self {
        self.restoration_id = incular_core::RestorationKey::new(id).ok();
        self
    }

    #[must_use]
    pub fn is_reverse(&self) -> bool {
        self.reverse
    }

    #[must_use]
    pub fn is_page_snapping(&self) -> bool {
        self.page_snapping
    }

    #[must_use]
    pub fn viewport_fraction_value(&self) -> f32 {
        self.viewport_fraction
    }

    /// Whether the first and last fractional pages are centered.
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

    /// Returns the configured page axis.
    #[must_use]
    pub fn get_scroll_direction(&self) -> Axis {
        self.scroll_direction
    }
}

/// The default controller belongs to the mounted view. Rebuilding a
/// descriptor (including toggling page-snapping physics) is not a remount.
struct MountedPageView {
    implicit_controller: RefCell<Option<PageController>>,
    position: RefCell<Option<(PageController, Rc<ScrollController>)>>,
    last_reported_page: Cell<usize>,
    storage: RefCell<Option<PageStorageBinding>>,
}

struct PageStorageBinding {
    bucket: crate::PageStorageBucket,
    key: crate::PageStorageKey,
    controller: ScrollController,
    _listener: ScrollNotificationSubscription,
}

impl MountedPageView {
    fn position_for(&self, controller: &PageController) -> ScrollController {
        let mut slot = self.position.borrow_mut();
        if let Some((owner, position)) = slot.as_ref()
            && *owner == *controller
        {
            return (**position).clone();
        }
        let position = controller.mount_position();
        *slot = Some((controller.clone(), Rc::clone(&position)));
        (*position).clone()
    }

    fn sync_storage(
        &self,
        context: &crate::BuildContext<'_>,
        key: Option<crate::PageStorageKey>,
        controller: &PageController,
        scroll: &ScrollController,
        fraction: f32,
    ) {
        let new_position = scroll.metric_owner().is_none();
        if new_position {
            scroll.configure_initial_page(controller.initial_page() as f32, fraction);
        }
        let target = key
            .filter(|_| scroll.keep_scroll_offset())
            .and_then(|key| Some((crate::PageStorage::maybe_of(context)?, key)));
        let previous = self.storage.borrow_mut().take();
        let Some((bucket, key)) = target else {
            return;
        };
        if previous.as_ref().is_some_and(|binding| {
            binding.bucket == bucket && binding.key == key && binding.controller == *scroll
        }) {
            *self.storage.borrow_mut() = previous;
            return;
        }
        // Restoration initializes a fresh position, not a retained position
        // during a descriptor rebuild or an ancestor update.
        if new_position && let Some(page) = bucket.read_state(&key).and_then(|value| value.as_f64())
        {
            scroll.restore_page_from_storage(page as f32, fraction);
        }
        let listener = scroll.add_listener({
            let bucket = bucket.clone();
            let key = key.clone();
            let scroll = scroll.clone();
            move |notification| {
                let settled = match notification.kind {
                    ScrollNotificationType::End => true,
                    ScrollNotificationType::Update => scroll.current_activity_id().is_none(),
                    _ => false,
                };
                if settled && let Some(page) = scroll.page_for_handoff() {
                    bucket.write_state(&key, f64::from(page));
                }
                false
            }
        });
        *self.storage.borrow_mut() = Some(PageStorageBinding {
            bucket,
            key,
            controller: scroll.clone(),
            _listener: listener,
        });
    }
}

impl crate::tree::RetainedState for MountedPageView {
    fn rebind_revision(&self, _: Rc<Cell<u64>>) {}
}

impl From<PageView> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: PageView) -> Self {
        debug_assert!(
            value
                .scroll_cache_extent
                .is_none_or(|extent| { (extent.value() > 0.) == value.allow_implicit_scrolling }),
            "scroll cache extent and implicit scrolling must be consistent"
        );
        let initial_page = value
            .controller
            .as_ref()
            .map_or(0, PageController::initial_page);
        let key = value.page_storage_key.clone();
        let widget = Widget::mount_scoped_builder(
            move |_| MountedPageView {
                implicit_controller: RefCell::new(None),
                position: RefCell::new(None),
                last_reported_page: Cell::new(initial_page),
                storage: RefCell::new(None),
            },
            move |state, context| build_mounted_page_view(value.clone(), state, context),
        )
        .written_as("PageView", crate::CreationSite::here());
        if let Some(key) = key {
            widget.with_key(key)
        } else {
            widget
        }
    }
}

fn build_mounted_page_view(
    mut value: PageView,
    state: &Rc<MountedPageView>,
    context: &crate::BuildContext<'_>,
) -> Widget {
    let controller = {
        let mut implicit = state.implicit_controller.borrow_mut();
        if let Some(explicit) = value.controller.as_ref() {
            implicit.take();
            explicit.clone()
        } else {
            implicit.get_or_insert_with(PageController::default).clone()
        }
    };
    if let Some(fraction) = controller.configured_viewport_fraction() {
        value.viewport_fraction = fraction.max(0.01);
    }
    let fraction = value.viewport_fraction;
    let on_page_changed = value.on_page_changed.take();
    let key = value.page_storage_key.take();
    let inherit = value.physics.is_none().then_some(if value.page_snapping {
        InheritedPhysics::Page
    } else {
        InheritedPhysics::Scroll
    });
    let scroll = state.position_for(&controller);
    state.sync_storage(context, key, &controller, &scroll, fraction);
    let behavior = value
        .scroll_behavior
        .take()
        .unwrap_or_else(|| crate::ScrollConfiguration::of(context).scrollbars(false));
    let restoration_id = value.restoration_id.take();
    let view = inherit_physics(
        page_view_widget(value, scroll.clone()).with_sliver_restoration_id(restoration_id),
        inherit,
    );
    // Apply it only to this controller. Nested or sibling scrollables
    // still resolve their own inherited and explicit policies.
    let view = Widget::environment_scope(
        ScopedScrollableBehavior {
            controller: scroll,
            behavior: Some(Rc::new(behavior)),
            allow_primary_scroll_actions: true,
        },
        view,
    );
    let listener = on_page_changed.map(|callback| {
        let state = state.clone();
        Rc::new(move |notification: ScrollNotification| {
            if notification.depth == 0
                && notification.kind == incular_scroll::ScrollNotificationType::Update
                && notification.metrics.viewport_dimension > 0.
            {
                let page = page_from_notification(notification.metrics, fraction);
                if state.last_reported_page.replace(page) != page {
                    callback(page);
                }
            }
            false
        }) as Rc<dyn Fn(ScrollNotification) -> bool>
    });
    Widget::notification_listener(listener, view)
}

// Flutter rounds the notification's raw page, not the centered page
// returned by PageController for an oversized viewport fraction.
fn page_from_notification(metrics: incular_scroll::ScrollMetrics, fraction: f32) -> usize {
    metrics
        .page_metrics()
        .unwrap_or_else(|| incular_scroll::PageMetrics::new(metrics, fraction))
        .page()
        .round() as usize
}

fn page_view_widget(value: PageView, controller: ScrollController) -> Widget {
    let cache_extent = value.effective_scroll_cache_extent();
    let fraction = value.viewport_fraction.max(0.01);
    // Page snapping is the outer policy. The supplied physics handle
    // release at outward edges, not in-range page settling.
    let physics_for_extent = || {
        let physics = value.physics.unwrap_or_default();
        let physics = if value.page_snapping {
            ScrollPhysics::PAGE.apply_to(physics)
        } else {
            physics
        };
        physics
            .with_page_geometry(fraction)
            .with_implicit_scrolling(value.allow_implicit_scrolling)
    };
    match value
        .strategy
        .unwrap_or_else(|| PageViewStrategy::Children(value.children))
    {
        PageViewStrategy::Children(children) => {
            let sliver = SliverFillViewport::new(children)
                .viewport_fraction(fraction)
                .pad_ends(value.pad_ends)
                .allow_implicit_scrolling(value.allow_implicit_scrolling)
                .fallback_extent(WidgetDefaults::DEFAULT.sliver_fill_viewport_extent);
            let render =
                sliver.create_render_sliver(&controller, value.scroll_direction, value.reverse);
            single_sliver_viewport_with_options(
                SliverViewportOptions {
                    controller,
                    axis: value.scroll_direction,
                    reverse: value.reverse,
                    physics: physics_for_extent(),
                    cache_extent: 0.,
                    clip_behavior: value.clip_behavior,
                    drag_start_behavior: value.drag_start_behavior,
                    hit_test_behavior: value.hit_test_behavior,
                    shrink_wrap: false,
                },
                render,
            )
        }
        PageViewStrategy::Builder {
            page_count,
            unbounded,
            builder,
            find_child_index,
        } => {
            let sliver = SliverFillViewport::from_builder(page_count, builder);
            let sliver = if unbounded {
                sliver.without_child_count()
            } else {
                sliver
            }
            .with_child_index_lookup(find_child_index)
            .viewport_fraction(fraction)
            .pad_ends(value.pad_ends)
            .allow_implicit_scrolling(value.allow_implicit_scrolling)
            .fallback_extent(WidgetDefaults::DEFAULT.sliver_fill_viewport_extent);
            let render =
                sliver.create_render_sliver(&controller, value.scroll_direction, value.reverse);
            single_sliver_viewport_with_options(
                SliverViewportOptions {
                    controller,
                    axis: value.scroll_direction,
                    reverse: value.reverse,
                    physics: physics_for_extent(),
                    cache_extent: 0.,
                    clip_behavior: value.clip_behavior,
                    drag_start_behavior: value.drag_start_behavior,
                    hit_test_behavior: value.hit_test_behavior,
                    shrink_wrap: false,
                },
                render,
            )
        }
    }
    .with_sliver_cache_extent(cache_extent)
    .with_sliver_child_layout_observer(value.layout_observer)
    .with_exact_sliver_cache_window()
    .with_ambient_sliver_axis()
    .written_as("PageView", crate::CreationSite::default())
}
