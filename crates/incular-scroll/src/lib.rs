//! Widget-independent scroll state, physics, and scrollbar geometry.

mod activity;
mod animation_completion;
mod attachment;
mod ballistic;
mod controller;
mod coordinator;
mod extent_index;
mod fixed_extent;
mod item_scroll;
mod metrics;
mod notifications;
mod physics;
mod physics_chain;
mod restoration;
mod scrollbar;
mod sliver;
mod sliver_paint_bounds;
mod tracking;

pub use activity::{
    ActivityId, ActivityOrigin, DragStartBehavior, OwnedActivity, OwnedDrive,
    ScrollViewKeyboardDismissBehavior,
};
pub use animation_completion::{
    ScrollAnimationCompletion, ScrollAnimationSignal, ScrollDriveMove, ScrollDriveRequest,
    ScrollDriveSample,
};
pub use attachment::{
    AttachmentConflict, MetricAttachment, MetricOwner, MetricWriteError, ScrollBounds,
    ViewportMetricsUpdate, ViewportPositionHandoff,
};
pub use ballistic::{
    ClampingScrollSimulation, FlingSimulation, FlingSimulationKind, ScrollSpring, ScrollTolerance,
};
pub use controller::{
    ScrollAnimation, ScrollController, ScrollControllerError, ViewportOffset, page_for_pixels,
    pixels_for_page,
};
pub use coordinator::{NestedScrollCoordinator, NestedScrollViewCoordinator, ScrollDriveDelegate};
pub use extent_index::{ExtentIndexMetrics, MeasuredExtentIndex};
pub use fixed_extent::FixedExtentSliverMetrics;
pub use item_scroll::{
    ItemPosition, ItemRequest, ItemScrollController, ItemTarget, ScrollItemSource,
};
pub use metrics::{PageMetrics, PageMetricsUpdate, ScrollMetrics};
pub use notifications::{
    ScrollDragDetails, ScrollMetricsNotification, ScrollNotification, ScrollNotificationContext,
    ScrollNotificationSubscription, ScrollNotificationType,
};
pub use physics::{
    BoundaryPhysics, ClampingScrollPhysics, RedundantBoundaryRequest, ScrollBallisticFactory,
    ScrollDecelerationRate, ScrollDeferredLoadingHeuristic, ScrollDelta, ScrollPhysics,
    ScrollSpringStep, Scrollability, SnapPhysics,
};
pub use physics_chain::ScrollPhysicsKind;
pub use scrollbar::{
    ScrollbarGeometry, ScrollbarStyle, scrollbar_geometry, scrollbar_geometry_for_axis,
};
pub use sliver::{
    SliverConstraints, SliverConstraintsValidationError, SliverGeometry,
    SliverGeometryValidationError, SliverGrowthDirection, SliverLayoutDimensions,
    SliverUserScrollDirection, apply_growth_direction_to_axis_direction,
};

pub use sliver_paint_bounds::SliverPaintBounds;
pub use tracking::TrackingScrollController;
