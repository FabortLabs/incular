//! Box-level reorderable widgets and the indexed drag-start wrappers.
//!
//! The retained sliver owns the reorder operation.  These descriptors only
//! add the box scroll-view configuration and leave a small marker around a
//! listener child; the sliver consumes that marker while it materializes the
//! row, which keeps the listener useful even when it wraps only a drag handle.

use incular_core::finite_non_negative;
use std::{cell::RefCell, rc::Rc};

use incular_animation::DoubleAnimation;
use incular_config::{Axis, Clip, EdgeInsets, WidgetDefaults};
use incular_scroll::{ScrollController, ScrollPhysics};

use super::{ListItemExtentBuilder, ReorderItemProxyDecorator, Sliver};
use crate::{Listener, MetaData, SliverReorderController, SliverReorderableList, Widget};
use crate::{raw_input::RawInputKind, tree::WidgetKind};

/// Internal description left by a reorderable drag-start listener until its
/// containing reorderable sliver materializes the row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ReorderableListenerSpec {
    pub(crate) index: usize,
    pub(crate) enabled: bool,
    pub(crate) delayed: bool,
}

fn marker_spec(widget: &Widget) -> Option<ReorderableListenerSpec> {
    let WidgetKind::RawInput {
        kind,
        child: Some(_),
        ..
    } = widget.kind()
    else {
        return None;
    };
    let RawInputKind::MetaData { data, .. } = kind.as_ref() else {
        return None;
    };
    data.downcast_ref::<ReorderableListenerSpec>().copied()
}

/// Removes one listener marker and replaces it with the widget made by
/// `wrap`.  Traversal covers every retained single-child and collection
/// widget, so a listener can be placed on an entire item or on an internal
/// drag handle without changing the visual tree.
pub(crate) fn install_listener(
    widget: &mut Widget,
    wrap: &mut impl FnMut(Widget, ReorderableListenerSpec) -> Widget,
) -> Option<ReorderableListenerSpec> {
    // Descending through `kind_mut` copies shared descriptors, so only walk
    // subtrees that actually hold a marker.
    if !contains_marker(widget) {
        return None;
    }
    if let Some(spec) = marker_spec(widget) {
        let key = widget.key().cloned();
        let WidgetKind::RawInput { child, .. } = widget.kind_mut() else {
            unreachable!("listener marker must be raw input");
        };
        let child = child.take().expect("listener marker has a child");
        *widget = if spec.enabled {
            let mut wrapped = wrap(child, spec);
            wrapped.set_key(key);
            wrapped
        } else if key.is_some() {
            // Keep the disabled listener's own key without replacing a
            // distinct key on its child.
            let mut listener = Widget::from(Listener::new(child));
            listener.set_key(key);
            listener
        } else {
            child
        };
        return Some(spec);
    }

    match widget.kind_mut() {
        WidgetKind::Banner { child, .. } => child
            .as_mut()
            .and_then(|child| install_listener(child, wrap)),
        WidgetKind::Button(spec) => spec
            .child
            .as_mut()
            .and_then(|child| install_listener(child, wrap)),
        WidgetKind::RawInput { child, .. }
        | WidgetKind::ColorFiltered { child, .. }
        | WidgetKind::ShaderMask { child, .. }
        | WidgetKind::BackdropFilter { child, .. }
        | WidgetKind::ClipRect { child, .. }
        | WidgetKind::ClipRRect { child, .. }
        | WidgetKind::FittedBox { child, .. }
        | WidgetKind::Transform { child, .. }
        | WidgetKind::Colored { child, .. }
        | WidgetKind::Decorated { child, .. }
        | WidgetKind::Limited { child, .. }
        | WidgetKind::Placeholder { child, .. }
        | WidgetKind::Fractional { child, .. }
        | WidgetKind::ProxyLayout { child, .. }
        | WidgetKind::Overflow { child, .. }
        | WidgetKind::SizedOverflow { child, .. }
        | WidgetKind::Unconstrained { child, .. }
        | WidgetKind::ClipPath { child, .. }
        | WidgetKind::Align { child, .. }
        | WidgetKind::Padding { child, .. }
        | WidgetKind::Constrained { child, .. } => child
            .as_mut()
            .and_then(|child| install_listener(child, wrap)),
        WidgetKind::SelectionArea { child, .. }
        | WidgetKind::SelectionContainer { child, .. }
        | WidgetKind::SelectionListener { child, .. }
        | WidgetKind::IndexedSemantics { child, .. }
        | WidgetKind::SemanticsDebugger { child, .. }
        | WidgetKind::Baseline { child, .. }
        | WidgetKind::RepaintBoundary { child, .. }
        | WidgetKind::AnimationTicker { child, .. }
        | WidgetKind::Gesture { child, .. }
        | WidgetKind::Draggable { child, .. }
        | WidgetKind::DragTarget { child, .. }
        | WidgetKind::IgnorePointer { child, .. }
        | WidgetKind::AbsorbPointer { child, .. }
        | WidgetKind::Flexible { child, .. }
        | WidgetKind::Positioned { child, .. }
        | WidgetKind::ClipOval { child, .. }
        | WidgetKind::Visibility { child, .. }
        | WidgetKind::AspectRatio { child, .. }
        | WidgetKind::SizeObserver { child, .. }
        | WidgetKind::Scroll { child, .. }
        | WidgetKind::RawScrollbar { child, .. }
        | WidgetKind::DraggableScrollableActuator { child, .. }
        | WidgetKind::PersistentHeader { child, .. }
        | WidgetKind::NotificationListener { child, .. }
        | WidgetKind::Translate { child, .. }
        | WidgetKind::InlineScale { child, .. }
        | WidgetKind::Scale { child, .. }
        | WidgetKind::Affine { child, .. }
        | WidgetKind::Rotation { child, .. }
        | WidgetKind::Opacity { child, .. }
        | WidgetKind::ImageFilterChain { child, .. }
        | WidgetKind::Blur { child, .. }
        | WidgetKind::ViewportStretch { child, .. }
        | WidgetKind::DropShadow { child, .. }
        | WidgetKind::Blend { child, .. }
        | WidgetKind::AnnotatedRegion { child, .. }
        | WidgetKind::CompositedTransformTarget { child, .. }
        | WidgetKind::CompositedTransformFollower { child, .. }
        | WidgetKind::LayoutId { child, .. } => install_listener(child, wrap),
        WidgetKind::Flex { children, .. }
        | WidgetKind::ListBody { children, .. }
        | WidgetKind::OverflowBar { children, .. }
        | WidgetKind::Wrap { children, .. }
        | WidgetKind::Table { children, .. }
        | WidgetKind::Stack { children, .. }
        | WidgetKind::CustomLayout { children, .. }
        | WidgetKind::IndexedStack { children, .. } => children
            .iter_mut()
            .find_map(|child| install_listener(child, wrap)),
        WidgetKind::CustomPaint { children, .. } => children
            .iter_mut()
            .find_map(|child| install_listener(child, wrap)),
        WidgetKind::Box { .. }
        | WidgetKind::Shape { .. }
        | WidgetKind::Text { .. }
        | WidgetKind::SelectableText { .. }
        | WidgetKind::Image { .. }
        | WidgetKind::TextField(_)
        | WidgetKind::ListWheelScrollView { .. }
        | WidgetKind::ListWheelViewport { .. }
        | WidgetKind::DraggableScrollableSheet { .. }
        | WidgetKind::TwoDimensionalScrollView { .. }
        | WidgetKind::TwoDimensionalViewport { .. }
        | WidgetKind::LayoutBuilder { .. }
        | WidgetKind::SliverViewport { .. } => None,
    }
}

fn contains_marker(widget: &Widget) -> bool {
    // Iterative: deep widget trees must not overflow the stack.
    let mut stack = vec![widget];
    while let Some(widget) = stack.pop() {
        if marker_spec(widget).is_some() {
            return true;
        }
        stack.extend(widget.kind().structure().children);
    }
    false
}

fn listener_widget(child: Widget, spec: ReorderableListenerSpec) -> Widget {
    MetaData::new(spec).child(child).into()
}

/// A wrapper that starts a reorder drag as soon as its pointer sequence
/// becomes an accepted drag.  In a reorderable list this is normally used for
/// a small drag handle.
#[derive(Clone)]
pub struct ReorderableDragStartListener {
    child: Widget,
    index: usize,
    enabled: bool,
}

impl ReorderableDragStartListener {
    /// Creates an enabled immediate drag-start listener for `index`.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(index: usize, child: impl Into<Widget>) -> Self {
        Self {
            child: child.into(),
            index,
            enabled: true,
        }
    }

    /// Alternative child-first spelling for callers mirroring Flutter's
    /// named `child`/`index` constructor arguments.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn with_child(child: impl Into<Widget>, index: usize) -> Self {
        Self::new(index, child)
    }

    /// Enables or disables this listener without removing its child.
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    #[must_use]
    pub const fn index(&self) -> usize {
        self.index
    }

    #[must_use]
    pub const fn is_enabled(&self) -> bool {
        self.enabled
    }
}

impl From<ReorderableDragStartListener> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: ReorderableDragStartListener) -> Self {
        listener_widget(
            value.child,
            ReorderableListenerSpec {
                index: value.index,
                enabled: value.enabled,
                delayed: false,
            },
        )
    }
}

/// A wrapper that starts a reorder drag only after a long press has been
/// recognized.  It is normally used around an entire reorderable item on
/// touch-oriented platforms.
#[derive(Clone)]
pub struct ReorderableDelayedDragStartListener {
    child: Widget,
    index: usize,
    enabled: bool,
}

impl ReorderableDelayedDragStartListener {
    /// Creates an enabled delayed drag-start listener for `index`.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(index: usize, child: impl Into<Widget>) -> Self {
        Self {
            child: child.into(),
            index,
            enabled: true,
        }
    }

    /// Alternative child-first spelling for callers mirroring Flutter's
    /// named `child`/`index` constructor arguments.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn with_child(child: impl Into<Widget>, index: usize) -> Self {
        Self::new(index, child)
    }

    /// Enables or disables this listener without removing its child.
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    #[must_use]
    pub const fn index(&self) -> usize {
        self.index
    }

    #[must_use]
    pub const fn is_enabled(&self) -> bool {
        self.enabled
    }
}

impl From<ReorderableDelayedDragStartListener> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: ReorderableDelayedDragStartListener) -> Self {
        listener_widget(
            value.child,
            ReorderableListenerSpec {
                index: value.index,
                enabled: value.enabled,
                delayed: true,
            },
        )
    }
}

/// A box scrolling container that allows its indexed children to be
/// interactively reordered.
#[derive(Clone)]
pub struct ReorderableList {
    item_count: usize,
    item_builder: Rc<dyn Fn(usize) -> Widget>,
    order_controller: SliverReorderController,
    on_reorder: Option<Rc<dyn Fn(usize, usize)>>,
    on_reorder_item: Option<Rc<dyn Fn(usize, usize)>>,
    on_reorder_start: Option<Rc<dyn Fn(usize)>>,
    on_reorder_end: Option<Rc<dyn Fn(usize)>>,
    auto_scroll_velocity: f32,
    proxy_decorator: Option<Rc<ReorderItemProxyDecorator>>,
    item_extent: Option<f32>,
    item_extent_builder: Option<ListItemExtentBuilder>,
    prototype_item: Option<Widget>,
    scroll_direction: Axis,
    reverse: bool,
    shrink_wrap: bool,
    controller: Option<ScrollController>,
    padding: Option<EdgeInsets>,
    cache_extent: f32,
    physics: Option<ScrollPhysics>,
    clip_behavior: Clip,
}

impl ReorderableList {
    /// Creates a lazy reorderable list with `item_count` logical children.
    ///
    /// As with the sliver form, signed counts must be validated before construction.
    ///
    /// ```compile_fail,E0600
    /// use incular_widgets::{ReorderableList, SizedBox};
    /// let invalid = ReorderableList::new(-1, |_| SizedBox::shrink());
    /// ```
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new<W>(item_count: usize, builder: impl Fn(usize) -> W + 'static) -> Self
    where
        W: Into<Widget> + 'static,
    {
        Self {
            item_count,
            item_builder: Rc::new(move |index| builder(index).into()),
            order_controller: SliverReorderController::new(item_count),
            on_reorder: None,
            on_reorder_item: None,
            on_reorder_start: None,
            on_reorder_end: None,
            auto_scroll_velocity: super::sliver_lists::DEFAULT_REORDER_AUTO_SCROLL_VELOCITY,
            proxy_decorator: None,
            item_extent: None,
            item_extent_builder: None,
            prototype_item: None,
            scroll_direction: WidgetDefaults::DEFAULT.scroll_direction,
            reverse: false,
            shrink_wrap: false,
            controller: None,
            padding: None,
            cache_extent: WidgetDefaults::DEFAULT.sliver_cache_extent,
            physics: None,
            clip_behavior: WidgetDefaults::DEFAULT.scroll_clip_behavior,
        }
    }

    /// Builder-named alias matching Flutter's `ReorderableList.builder`
    /// spelling while retaining the crate's ordinary Rust constructor.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn builder<W>(item_count: usize, builder: impl Fn(usize) -> W + 'static) -> Self
    where
        W: Into<Widget> + 'static,
    {
        Self::new(item_count, builder)
    }

    #[must_use]
    pub const fn item_count(&self) -> usize {
        self.item_count
    }

    /// Supplies the retained logical-order controller used by the list.
    #[must_use]
    pub fn with_reorder_controller(mut self, controller: SliverReorderController) -> Self {
        self.order_controller = controller;
        self
    }

    #[must_use]
    pub fn reorder_controller(&self) -> SliverReorderController {
        self.order_controller.clone()
    }

    /// Receives Flutter's legacy `(old_index, insertion_index)` callback.  An
    /// insertion index after the old item is intentionally one larger than
    /// the final post-removal slot.
    #[must_use]
    pub fn on_reorder(mut self, callback: impl Fn(usize, usize) + 'static) -> Self {
        self.on_reorder = Some(Rc::new(callback));
        self.on_reorder_item = None;
        self
    }

    /// Receives `(old_index, final_index)` after the old item is removed.
    #[must_use]
    pub fn on_reorder_item(mut self, callback: impl Fn(usize, usize) + 'static) -> Self {
        self.on_reorder_item = Some(Rc::new(callback));
        self.on_reorder = None;
        self
    }

    #[must_use]
    pub fn on_reorder_start(mut self, callback: impl Fn(usize) + 'static) -> Self {
        self.on_reorder_start = Some(Rc::new(callback));
        self
    }

    /// Receives the insertion index before the dragged row is removed.
    #[must_use]
    pub fn on_reorder_end(mut self, callback: impl Fn(usize) + 'static) -> Self {
        self.on_reorder_end = Some(Rc::new(callback));
        self
    }

    /// Decorates only the floating drag item using its lift/drop animation.
    #[must_use]
    pub fn proxy_decorator(
        mut self,
        decorator: impl Fn(Widget, usize, DoubleAnimation) -> Widget + 'static,
    ) -> Self {
        self.proxy_decorator = Some(Rc::new(decorator));
        self
    }

    /// Sets scroll speed while a drag proxy extends beyond the viewport.
    /// The Flutter default is 50; zero disables edge scrolling.
    #[must_use]
    pub fn auto_scroller_velocity_scalar(mut self, velocity: f32) -> Self {
        self.auto_scroll_velocity = finite_non_negative(velocity);
        self
    }

    #[must_use]
    pub fn item_extent(mut self, extent: f32) -> Self {
        self.item_extent = extent.is_finite().then_some(extent.max(0.));
        self.item_extent_builder = None;
        self.prototype_item = None;
        self
    }

    #[must_use]
    pub fn item_extent_builder(mut self, builder: impl Fn(usize) -> f32 + 'static) -> Self {
        self.item_extent_builder = Some(ListItemExtentBuilder::Indexed(Rc::new(builder)));
        self.item_extent = None;
        self.prototype_item = None;
        self
    }

    /// Constrains each visual slot using its live sliver layout dimensions.
    /// Returning `None` ends the list at that slot.
    #[must_use]
    pub fn item_extent_builder_with_dimensions(
        mut self,
        builder: impl Fn(usize, incular_scroll::SliverLayoutDimensions) -> Option<f32> + 'static,
    ) -> Self {
        self.item_extent_builder = Some(ListItemExtentBuilder::WithDimensions(Rc::new(builder)));
        self.item_extent = None;
        self.prototype_item = None;
        self
    }

    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn prototype_item(mut self, prototype: impl Into<Widget>) -> Self {
        self.prototype_item = Some(prototype.into());
        self.item_extent = None;
        self.item_extent_builder = None;
        self
    }

    #[must_use]
    pub fn scroll_direction(mut self, direction: Axis) -> Self {
        self.scroll_direction = direction;
        self
    }

    #[must_use]
    pub fn reverse(mut self, reverse: bool) -> Self {
        self.reverse = reverse;
        self
    }

    #[must_use]
    pub fn shrink_wrap(mut self, shrink_wrap: bool) -> Self {
        self.shrink_wrap = shrink_wrap;
        self
    }

    #[must_use]
    pub fn controller(mut self, controller: ScrollController) -> Self {
        self.controller = Some(controller);
        self
    }

    #[must_use]
    pub fn padding(mut self, padding: EdgeInsets) -> Self {
        self.padding = Some(padding);
        self
    }

    #[must_use]
    pub fn cache_extent(mut self, extent: f32) -> Self {
        self.cache_extent = finite_non_negative(extent);
        self
    }

    #[must_use]
    pub fn physics(mut self, physics: ScrollPhysics) -> Self {
        self.physics = Some(physics);
        self
    }

    #[must_use]
    pub fn clip_behavior(mut self, clip_behavior: Clip) -> Self {
        self.clip_behavior = clip_behavior;
        self
    }
}

impl From<ReorderableList> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: ReorderableList) -> Self {
        let controller = value.controller.unwrap_or_default();
        let order_controller = value.order_controller;
        order_controller.set_item_count(value.item_count);

        let builder = value.item_builder;
        let item_controller = order_controller.clone();
        let mut sliver = SliverReorderableList::new(value.item_count, move |item| {
            let index = item_controller.position_of(item).unwrap_or(item);
            builder(index)
        })
        .controller(order_controller)
        .auto_scroller_velocity_scalar(value.auto_scroll_velocity)
        .require_drag_listener(true);
        if let Some(decorator) = value.proxy_decorator {
            sliver = sliver
                .proxy_decorator(move |child, index, animation| decorator(child, index, animation));
        }
        if let Some(item_extent) = value.item_extent {
            sliver = sliver.item_extent(item_extent);
        } else if let Some(item_extent_builder) = value.item_extent_builder {
            sliver = match item_extent_builder {
                ListItemExtentBuilder::Indexed(builder) => {
                    sliver.item_extent_builder(move |index| builder(index))
                }
                ListItemExtentBuilder::WithDimensions(builder) => sliver
                    .item_extent_builder_with_dimensions(move |index, dimensions| {
                        builder(index, dimensions)
                    }),
            };
        } else if let Some(prototype_item) = value.prototype_item {
            sliver = sliver.prototype_item(prototype_item);
        }
        if let Some(callback) = value.on_reorder {
            sliver = sliver.on_reorder(move |old, new| callback(old, new));
        }
        if let Some(callback) = value.on_reorder_item {
            sliver = sliver.on_reorder_item(move |old, new| callback(old, new));
        }
        if let Some(callback) = value.on_reorder_start {
            sliver = sliver.on_reorder_start(move |index| callback(index));
        }
        if let Some(callback) = value.on_reorder_end {
            sliver = sliver.on_reorder_end(move |index| callback(index));
        }

        let mut render_sliver =
            sliver.create_render_sliver(&controller, value.scroll_direction, value.reverse);
        if let Some(padding) = value.padding {
            render_sliver = Box::new(super::PaddingRenderSliver {
                inner: RefCell::new(render_sliver),
                padding: padding.into(),
                safe_padding: None,
                resolved_main_axis: None,
                #[cfg(debug_assertions)]
                debug_padding: None,
            });
        }
        let inherit = value
            .physics
            .is_none()
            .then_some(super::scroll_views::InheritedPhysics::Scroll);
        let viewport = super::single_sliver_viewport_with_options(
            super::SliverViewportOptions {
                controller,
                axis: value.scroll_direction,
                reverse: value.reverse,
                physics: value.physics.unwrap_or_default(),
                cache_extent: value.cache_extent,
                clip_behavior: value.clip_behavior,
                drag_start_behavior: incular_core::DragStartBehavior::Start,
                hit_test_behavior: crate::gestures::HitTestBehavior::Opaque,
                shrink_wrap: value.shrink_wrap,
            },
            render_sliver,
        );
        super::inherit_physics(viewport, inherit)
    }
}
