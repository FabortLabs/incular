use incular_core::time::Instant;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    time::Duration,
};

use incular_animation::{AnimationController, Curve, Tween};
use incular_config::{Axis, Clip, Constraints, EdgeInsets, WidgetDefaults};
use incular_core::fast_hash::{FastBuildHasher, FastHashMap, FastHashSet};
use incular_core::{DragStartBehavior, Rect, Size};
use incular_scroll::{
    ItemScrollController, MeasuredExtentIndex, ScrollController, ScrollNotification,
    ScrollNotificationSubscription, ScrollNotificationType, ScrollPhysics, SliverConstraints,
    SliverGeometry, SliverGrowthDirection,
};
use typed_builder::TypedBuilder;

use crate::drag_drop::DragDropContext;
use crate::tree::{Key as WidgetKey, RetainedState, WidgetKind};
use crate::{Column, Draggable, Padding, Row, SizedBox, Widget};

mod edge_drag_auto_scroll;
pub use edge_drag_auto_scroll::{EdgeDragScrollError, EdgeDragViewport, EdgeDraggingAutoScroller};

type FixedSliverExtentEstimate = Rc<dyn Fn(incular_scroll::FixedExtentSliverMetrics) -> f64>;
type FindChildIndex = Rc<dyn Fn(&WidgetKey) -> Option<usize>>;
#[derive(Clone)]
struct ListIndexLookup {
    index: FindChildIndex,
    // An application callback observes all previously materialized keys.
    // A static list needs the map only to remap children it will park.
    include_active: bool,
}

type ExtentForLayout = Rc<dyn Fn(usize, incular_scroll::SliverLayoutDimensions) -> Option<f32>>;

#[derive(Clone)]
enum ListItemExtentBuilder {
    Indexed(Rc<dyn Fn(usize) -> f32>),
    WithDimensions(ExtentForLayout),
}

type SliverGridLayoutFactory = Rc<dyn Fn(SliverConstraints) -> Box<dyn SliverGridLayout>>;

type SliverLayoutBuilderFn = Rc<dyn Fn(SliverConstraints) -> Widget>;
type NestedSliverLayoutBuilderFn = Rc<dyn Fn(SliverConstraints) -> Box<dyn Sliver>>;

/// How far a keyboard or programmatic scroll action should move.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ScrollIncrementType {
    #[default]
    Line,
    Page,
}

/// The kind of request and the scrollable's live geometry at invocation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollIncrementDetails {
    pub increment_type: ScrollIncrementType,
    pub metrics: incular_scroll::ScrollMetrics,
}

/// Calculates a logical-pixel increment for a programmatic or keyboard scroll.
#[derive(Clone)]
pub struct ScrollIncrementCalculator(Rc<dyn Fn(ScrollIncrementDetails) -> f32>);

impl ScrollIncrementCalculator {
    #[must_use]
    pub fn new(calculate: impl Fn(ScrollIncrementDetails) -> f32 + 'static) -> Self {
        Self(Rc::new(calculate))
    }

    #[must_use]
    pub fn calculate(&self, details: ScrollIncrementDetails) -> f32 {
        (self.0)(details)
    }
}

impl PartialEq for ScrollIncrementCalculator {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

// Binds a low-level Scrollable's option through an application-supplied
// wrapper, without applying it to another controller nested below it.
#[derive(Clone)]
pub(crate) struct ScopedScrollIncrement {
    pub(crate) controller: ScrollController,
    pub(crate) calculator: ScrollIncrementCalculator,
}

/// A typed action request for the nearest retained scrollable. Invoke it
/// from a mounted element through the runtime action dispatcher.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ScrollIntent {
    pub direction: incular_config::AxisDirection,
    pub increment_type: ScrollIncrementType,
}

impl ScrollIntent {
    #[must_use]
    pub const fn new(direction: incular_config::AxisDirection) -> Self {
        Self {
            direction,
            increment_type: ScrollIncrementType::Line,
        }
    }

    #[must_use]
    pub const fn increment_type(mut self, increment_type: ScrollIncrementType) -> Self {
        self.increment_type = increment_type;
        self
    }
}

const DEFAULT_LAZY_ITEM_EXTENT: f32 = WidgetDefaults::DEFAULT.lazy_item_extent;
const DEFAULT_SLIVER_CACHE_EXTENT: f32 = WidgetDefaults::DEFAULT.sliver_cache_extent;

mod child_delegates;
mod ensure_visible;
mod geometry;
mod item_scroll;
mod layout;
mod lazy_builders;
mod masonry;
use lazy_builders::LazyBoxBuilder;
pub use lazy_builders::ScrollItemBuilderResult;
mod notifications;
mod reorderable;
mod scroll_views;
mod sliver_decoration;
mod sliver_descriptors;
pub use sliver_decoration::{
    SliverBoxPaintConfiguration, SliverBoxPainter, SliverBoxPainterFactory,
};
pub(crate) mod sliver_clip;
mod sliver_fade;
pub(crate) mod sliver_layer;
mod sliver_paint_geometry;
pub use sliver_clip::{ClipOverlapBehavior, SliverClipRRect, SliverClipRect};
mod grid_geometry;
mod sliver_lists;
mod sliver_semantics;

#[cfg(debug_assertions)]
pub(crate) use geometry::DebugSliverRegion;
pub(crate) use geometry::{
    MediaAxisPadding, PrimaryScrollSelection, SliverAxisResolution, SliverKeyboardDismissal,
    SliverRevealGeometry, SliverViewportDelegate, SliverViewportLayout, sliver_paint_slots,
};
#[doc(hidden)]
pub use geometry::{PackedGridReport, SliverKeepAliveSource};
pub use geometry::{
    RenderSliver, ScrollCacheExtent, SliverChildId, SliverChildLayout, SliverChildPlacement,
    SliverLayout, SliverMultiBoxAdaptorParentData, SliverPaddingExtents, SliverPaintOrder,
    SliverScrollDependency, SliverViewportConfig,
};
pub use grid_geometry::{SliverGridGeometry, SliverGridLayout, SliverGridRegularTileLayout};

pub use layout::SliverOverlapHandle;
pub(crate) use layout::overlap_layout_epoch;
use layout::{
    BoxRenderSliver, EmptyRenderSliver, FillRemainingRenderSliver, FixedExtentRenderSliver,
    FloatingHeaderRenderSliver, GridRenderSliver, HeaderPresentation, HeaderRenderSliver,
    HeaderScrollState, HeaderSnapFrame, LayoutBuilderRenderSliver, NaturalHeaderExtent,
    NaturalHeaderRenderSliver, NestedLayoutBuilderRenderSliver, OverlapAbsorberRenderSliver,
    OverlapInjectorRenderSliver, PaddingRenderSliver, ResizingHeaderRenderSliver,
    SequenceRenderSliver, SequenceViewportDelegate, SliverViewportOptions,
    VariableExtentRenderSliver, ViewportCenter, ViewportExtentRenderSliver, WidgetWrapRenderSliver,
    single_sliver_viewport, single_sliver_viewport_with_options, sliver_child_constraints,
    snap_activity_subscription, widget_main_extent_hint,
};
pub(crate) use layout::{
    adopt_reconciled_measurement, invalidate_transferred_measurement,
    sliver_uses_explicit_scroll_corrections,
};

pub use child_delegates::{
    SemanticIndexCallback, SliverChildBuilderDelegate, SliverChildDelegate, SliverChildListDelegate,
};
use child_delegates::{lazy_delegate_builder, lazy_grid_key_lookup};
pub use ensure_visible::{
    EnsureVisible, RevealedOffset, ScrollPositionAlignmentPolicy, ShowOnScreen,
};
pub use item_scroll::IndexedSliver;
#[doc(hidden)]
pub use item_scroll::{ItemSliver, ItemSliverPlace, SliverItemExtents, SliverItems};
pub use notifications::*;
pub use reorderable::{
    ReorderableDelayedDragStartListener, ReorderableDragStartListener, ReorderableList,
};
pub use scroll_views::*;
pub use sliver_descriptors::*;
pub use sliver_fade::{SliverAnimatedOpacity, SliverFadeTransition};
pub use sliver_lists::*;
pub use sliver_semantics::{SliverEnsureSemantics, SliverSemantics};
pub(crate) use sliver_semantics::{in_semantics_group, is_semantics_anchor};

/// Legacy explicit storage descriptor: its key is managed by its build
/// scope rather than inferred from the mounted PageStorageKey ancestors.
pub(crate) struct ExplicitScrollStorage;

type ExplicitStorageRegistration = (
    crate::PageStorageBucket,
    ScrollController,
    ScrollNotificationSubscription,
);

#[derive(Default)]
struct MountedExplicitScrollStorage(RefCell<Option<ExplicitStorageRegistration>>);

impl RetainedState for MountedExplicitScrollStorage {
    const DISPOSE_ON_UNMOUNT: bool = true;

    fn rebind_revision(&self, _revision: Rc<Cell<u64>>) {}

    fn dispose(&self) {
        self.0.borrow_mut().take();
    }
}

/// Flutter `ScrollPosition.restoreScrollOffset`/`saveScrollOffset` for a
/// scroll view keyed by `key`: with `keepScrollOffset`, the offset is read
/// from the nearest [`PageStorage`](crate::PageStorage) when the view is
/// built and written back whenever scrolling settles.
fn keep_scroll_offset(
    view: Widget,
    controller: &ScrollController,
    key: Option<crate::PageStorageKey>,
) -> Widget {
    let (selection, axis) = match view.kind() {
        WidgetKind::SliverViewport { config } => (config.primary_selection, config.axis),
        WidgetKind::Scroll {
            primary_selection,
            axis,
            ..
        } => (*primary_selection, *axis),
        _ => (PrimaryScrollSelection::Local, Axis::Vertical),
    };
    let Some(key) = key
        .filter(|_| selection != PrimaryScrollSelection::Local || controller.keep_scroll_offset())
    else {
        return view;
    };
    let controller = controller.clone();
    // A route can keep the descriptor after its body has unmounted.
    // Own the listener with the mounted position so reusing the descriptor
    // restores saved pixels and never inherits a detached subscription.
    Widget::mount_scoped_builder(
        |_| MountedExplicitScrollStorage::default(),
        move |state, context| {
            let subscription = &state.0;
            let selected = (selection != PrimaryScrollSelection::Local)
                .then(|| context.depend_on::<crate::environment::PrimaryScrollScope>())
                .flatten()
                .and_then(|scope| {
                    selection.resolve(
                        scope,
                        crate::ScrollConfiguration::of(context).get_platform(),
                        axis,
                    )
                })
                .unwrap_or_else(|| controller.clone());
            let desired = selected
                .keep_scroll_offset()
                .then(|| crate::PageStorage::maybe_of(context))
                .flatten()
                .map(|bucket| (bucket, selected));
            let current = subscription
                .borrow()
                .as_ref()
                .map(|(bucket, controller, _)| (bucket.clone(), controller.clone()));
            if desired != current {
                *subscription.borrow_mut() = desired.map(|(bucket, controller)| {
                    if controller.attachment_id().is_none()
                        && let Some(offset) =
                            bucket.read_state(&key).and_then(|value| value.as_f64())
                    {
                        controller.configure_initial_scroll_offset(offset as f32);
                    }
                    let listener = {
                        let bucket = bucket.clone();
                        let key = key.clone();
                        let controller = controller.clone();
                        controller.clone().add_listener(move |notification| {
                            // `didEndScroll`: an activity ended, or an idle jump
                            // moved the position.
                            let settled = match notification.kind {
                                incular_scroll::ScrollNotificationType::End => true,
                                incular_scroll::ScrollNotificationType::Update => {
                                    controller.current_activity_id().is_none()
                                }
                                _ => false,
                            };
                            if settled {
                                bucket.write_state(&key, f64::from(controller.offset()));
                            }
                            false
                        })
                    };
                    (bucket, controller, listener)
                });
            }
            Widget::environment_scope(ExplicitScrollStorage, view.clone())
        },
    )
}
