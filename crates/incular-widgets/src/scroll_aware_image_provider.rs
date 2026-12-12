//! Flutter's `ScrollAwareImageProvider`
//! (`widgets/scroll_aware_image_provider.dart`) and
//! `Scrollable.recommendDeferredLoadingForContext`
//! (`widgets/scrollable.dart`): image resolution waits while the nearest
//! scroll view moves too fast for the image to matter.

use std::{
    cell::Cell,
    fmt,
    hash::{Hash, Hasher},
    rc::Rc,
};

use incular_config::{Axis, AxisDirection};
use incular_image::{
    AnyImageProvider, ImageConfiguration, ImageError, ImageHandle, ImageProvider, ImageStream,
};
use incular_scroll::{ScrollController, ScrollNotification, ScrollPhysics};

use crate::{
    BuildContext, Scrollable,
    tree::{ElementId, RenderKind, WidgetTree},
};

/// The position and direction resolved from a mounted scroll view.
#[derive(Clone, Debug, PartialEq)]
pub struct ScrollableState {
    controller: ScrollController,
    direction: AxisDirection,
    physics: ScrollPhysics,
}

impl ScrollableState {
    pub(crate) fn for_viewport(
        tree: &WidgetTree,
        viewport: ElementId,
        axis: Option<Axis>,
    ) -> Option<Self> {
        let render = tree.render_id(viewport)?;
        let (controller, found_axis, reverse, physics) = match tree.render_object_kind(render)? {
            RenderKind::Scroll {
                controller,
                axis,
                reverse,
                physics,
                ..
            } => (controller, *axis, *reverse, *physics),
            RenderKind::SliverViewport { config } => (
                &config.controller,
                config.axis,
                config.reverse,
                config.physics,
            ),
            RenderKind::ListWheelViewport { config }
            | RenderKind::ListWheelScrollView { config } => {
                let (controller, physics) = config.scroll_interaction();
                (controller, Axis::Vertical, false, physics)
            }
            RenderKind::TwoDimensionalViewport { config }
            | RenderKind::TwoDimensionalScrollView { config } => config
                .scroll_interactions()
                .into_iter()
                .find(|(_, found, _, _)| *found == axis.unwrap_or_else(|| config.main_axis()))?,
            _ => return None,
        };
        if axis.is_some_and(|axis| axis != found_axis) {
            return None;
        }
        Some(Self::new(controller.clone(), found_axis, reverse, physics))
    }

    pub(crate) fn new(
        controller: ScrollController,
        axis: Axis,
        reverse: bool,
        physics: ScrollPhysics,
    ) -> Self {
        let direction = match (axis, reverse) {
            (Axis::Horizontal, false) => AxisDirection::Right,
            (Axis::Horizontal, true) => AxisDirection::Left,
            (Axis::Vertical, false) => AxisDirection::Down,
            (Axis::Vertical, true) => AxisDirection::Up,
        };
        Self {
            controller,
            direction,
            physics,
        }
    }

    #[must_use]
    pub const fn controller(&self) -> &ScrollController {
        &self.controller
    }

    #[must_use]
    pub const fn axis_direction(&self) -> AxisDirection {
        self.direction
    }
}

/// Flutter's `_ScrollableScope`: every scroll view provides the controller
/// of its position to its descendants.
#[derive(Clone)]
pub(crate) struct ScrollableScope {
    declared: ScrollableState,
    owner: Cell<Option<ElementId>>,
    inherited_physics: Option<bool>,
}

impl ScrollableScope {
    pub(crate) fn new(declared: ScrollableState, inherited_physics: Option<bool>) -> Self {
        Self {
            declared,
            owner: Cell::new(None),
            inherited_physics,
        }
    }

    pub(crate) fn bind_owner(&self, owner: ElementId) {
        self.owner.set(Some(owner));
    }

    pub(crate) fn matches(&self, declared: &ScrollableState, inherited: Option<bool>) -> bool {
        &self.declared == declared && self.inherited_physics == inherited
    }

    pub(crate) fn controller(&self) -> &ScrollController {
        self.declared.controller()
    }
}

fn lookup_scrollable(
    context: &BuildContext<'_>,
    axis: Option<Axis>,
    subscribe: bool,
) -> Option<ScrollableState> {
    let mut found = None;
    context.visit_inherited_scopes::<ScrollableScope>(|scope, track| {
        if axis.is_some_and(|axis| axis != scope.declared.direction.axis()) {
            return true;
        }
        if subscribe {
            track();
        }
        found = Some(
            scope
                .owner
                .get()
                .and_then(|owner| context.scrollable_state_for_owner(owner))
                .unwrap_or_else(|| scope.declared.clone()),
        );
        false
    });
    found
}

/// The longest side of the window in physical pixels, Flutter's
/// `View.of(context).physicalSize.longestSide`.
fn physical_longest_side(context: &BuildContext<'_>) -> f32 {
    let size = context.viewport();
    #[allow(clippy::cast_possible_truncation)]
    let scale = context.scale_factor() as f32;
    size.width.max(size.height) * scale
}

impl Scrollable {
    /// Resolves the originating scroll position from a bubbling notification.
    /// Returns `None` for controller-only events, removed viewports, or a
    /// notification from another retained tree. No inherited dependency is
    /// registered by this event-time lookup.
    #[must_use]
    pub fn maybe_of_notification(
        tree: &WidgetTree,
        notification: &ScrollNotification,
    ) -> Option<ScrollableState> {
        let viewport = ElementId(notification.context?.viewport_in(tree.tree_id())?);
        ScrollableState::for_viewport(tree, viewport, Some(notification.metrics.axis))
    }

    /// Subscribes to the nearest enclosing scroll position.
    #[must_use]
    pub fn maybe_of(context: &BuildContext<'_>) -> Option<ScrollableState> {
        lookup_scrollable(context, None, true)
    }

    /// Returns the nearest enclosing scroll position.
    ///
    /// # Panics
    ///
    /// Panics if there is no enclosing scroll view.
    #[must_use]
    pub fn of(context: &BuildContext<'_>) -> ScrollableState {
        Self::maybe_of(context).expect("Scrollable::of requires an enclosing scroll view")
    }

    /// Subscribes only to the nearest scroll position on the requested axis.
    #[must_use]
    pub fn maybe_of_axis(context: &BuildContext<'_>, axis: Axis) -> Option<ScrollableState> {
        lookup_scrollable(context, Some(axis), true)
    }

    /// Returns the nearest scroll position on the requested axis.
    ///
    /// # Panics
    ///
    /// Panics if there is no enclosing scroll position on that axis.
    #[must_use]
    pub fn of_axis(context: &BuildContext<'_>, axis: Axis) -> ScrollableState {
        Self::maybe_of_axis(context, axis)
            .expect("Scrollable::of_axis requires an enclosing scroll view on that axis")
    }

    /// Asks the nearest scroll position on this axis without subscribing.
    /// A view without a matching ancestor never defers loading.
    #[must_use]
    pub fn recommend_deferred_loading_for_axis(context: &BuildContext<'_>, axis: Axis) -> bool {
        Self::recommend_loading_for_view(context, Some(axis))
    }

    /// Flutter `Scrollable.recommendDeferredLoadingForContext`: whether the
    /// scroll view nearest to `context` moves fast enough that expensive
    /// work, such as resolving images, should wait. The answer comes from
    /// the scroll position's [`ScrollController::recommend_deferred_loading`]
    /// and is not tracked: a build that asks is not rebuilt when it changes.
    /// Without an enclosing scroll view it is `false`.
    ///
    /// Use [Self::recommend_deferred_loading_for_axis] to target one axis.
    #[must_use]
    pub fn recommend_deferred_loading_for_context(context: &BuildContext<'_>) -> bool {
        Self::recommend_loading_for_view(context, None)
    }

    fn recommend_loading_for_view(context: &BuildContext<'_>, axis: Option<Axis>) -> bool {
        // A statically mounted child can ask before first layout publishes
        // metrics to its controller. Use its owning view's current policy
        // instead of the controller's last published (or default) policy.
        lookup_scrollable(context, axis, false).is_some_and(|scope| {
            scope.controller.recommend_deferred_loading_for_view(
                scope
                    .physics
                    .with_device_pixel_ratio(context.scale_factor() as f32),
                scope.direction,
                physical_longest_side(context),
            )
        })
    }
}

/// What a [`ScrollAwareImageProvider`] keeps of the build context it was
/// made for, Flutter's `DisposableBuildContext`: the nearest scroll
/// position, the size of the window, and whether the widget that owns the
/// context has been disposed. Clones share the disposal.
#[derive(Clone)]
pub struct ScrollAwareContext {
    scrollable: Option<ScrollController>,
    physical_longest_side: f32,
    disposed: Rc<Cell<bool>>,
}

impl ScrollAwareContext {
    /// Captures `context`. The owner calls [`Self::dispose`] when it is
    /// disposed, as Flutter's `_ImageState.dispose` does.
    #[must_use]
    pub fn of(context: &BuildContext<'_>) -> Self {
        Self {
            scrollable: context
                .find::<ScrollableScope>()
                .map(|scope| scope.declared.controller),
            physical_longest_side: physical_longest_side(context),
            disposed: Rc::new(Cell::new(false)),
        }
    }

    /// A context outside any scroll view, which never defers.
    #[must_use]
    pub fn detached() -> Self {
        Self {
            scrollable: None,
            physical_longest_side: 0.,
            disposed: Rc::new(Cell::new(false)),
        }
    }

    /// Flutter `DisposableBuildContext.dispose`: providers made for this
    /// context stop resolving.
    pub fn dispose(&self) {
        self.disposed.set(true);
    }

    /// Whether [`Self::dispose`] was called on this context or a clone.
    #[must_use]
    pub fn is_disposed(&self) -> bool {
        self.disposed.get()
    }

    /// [`Scrollable::recommend_deferred_loading_for_context`] for the
    /// captured context.
    #[must_use]
    pub fn recommend_deferred_loading(&self) -> bool {
        self.scrollable.as_ref().is_some_and(|controller| {
            controller.recommend_deferred_loading(self.physical_longest_side)
        })
    }
}

impl PartialEq for ScrollAwareContext {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.disposed, &other.disposed)
    }
}

impl Eq for ScrollAwareContext {}

impl Hash for ScrollAwareContext {
    fn hash<H: Hasher>(&self, state: &mut H) {
        // Equality uses this allocation's identity, not its mutable disposed bit.
        Rc::as_ptr(&self.disposed).hash(state);
    }
}

impl fmt::Debug for ScrollAwareContext {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ScrollAwareContext")
            .field("in_scrollable", &self.scrollable.is_some())
            .field("disposed", &self.is_disposed())
            .finish()
    }
}

/// Flutter's `ScrollAwareImageProvider`: resolves `image_provider`, but
/// while the scroll view around its context is moving fast it returns a
/// loading stream and tries again on each later frame, resolving once the
/// scroll slows down. A disposed context never resolves.
///
/// [`ProviderImage`](crate::ProviderImage), and so
/// [`FadeInImage`](crate::FadeInImage), wraps every provider it resolves in
/// one, as Flutter's `Image` does. Warm or already-pending bundled
/// images are reused before checking scroll speed or disposal, and
/// touching a warm image refreshes its LRU position.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ScrollAwareImageProvider {
    context: ScrollAwareContext,
    image_provider: AnyImageProvider,
}

impl ScrollAwareImageProvider {
    /// Wraps `image_provider` for `context`.
    #[must_use]
    pub fn new(context: ScrollAwareContext, image_provider: AnyImageProvider) -> Self {
        Self {
            context,
            image_provider,
        }
    }

    /// The context the provider defers for.
    #[must_use]
    pub fn context(&self) -> &ScrollAwareContext {
        &self.context
    }

    /// The wrapped provider.
    #[must_use]
    pub fn image_provider(&self) -> &AnyImageProvider {
        &self.image_provider
    }

    /// `SchedulerBinding.scheduleFrameCallback` and the microtask after it:
    /// asks again on the next frame and hands `completer`'s stream to the
    /// real resolution once loading is no longer deferred.
    fn retry_next_frame(
        self,
        configuration: ImageConfiguration,
        completer: incular_image::ImageStreamCompleter,
    ) {
        incular_animation::scheduler::schedule_frame_callback(move |_| {
            if let Some(cached) = self.image_provider.resolve_cached(&configuration) {
                completer.follow(&cached);
                return;
            }
            let stream = completer.stream();
            if stream.has_assigned_source() {
                if let incular_image::ImageLoadState::Ready(image) = stream.frame_state() {
                    self.image_provider
                        .retain_resolved_frame(&configuration, &image);
                }
                // An explicitly supplied stream already owns the read.
                return;
            }
            if self.context.is_disposed() {
                return;
            }
            if self.context.recommend_deferred_loading() {
                self.retry_next_frame(configuration, completer);
                return;
            }
            completer.follow(&self.image_provider.resolve(&configuration));
        });
    }
}

impl ImageProvider for ScrollAwareImageProvider {
    fn load(&self) -> Result<ImageHandle, ImageError> {
        self.load_with(&ImageConfiguration::new())
    }

    fn load_with(&self, configuration: &ImageConfiguration) -> Result<ImageHandle, ImageError> {
        self.image_provider.load_with(configuration)
    }

    /// Flutter `resolveStreamForKey`.
    fn resolve(&self, configuration: &ImageConfiguration) -> ImageStream {
        if let Some(cached) = self.image_provider.resolve_cached(configuration) {
            return cached;
        }
        if self.context.is_disposed() {
            // Flutter returns without a completer: the stream never loads.
            return ImageStream::loading().0;
        }
        if !self.context.recommend_deferred_loading() {
            return self.image_provider.resolve(configuration);
        }
        let (stream, completer) = ImageStream::loading();
        self.clone()
            .retry_next_frame(configuration.clone(), completer);
        stream
    }
}
