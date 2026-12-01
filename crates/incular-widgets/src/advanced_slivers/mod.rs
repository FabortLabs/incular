//! Advanced retained slivers.
//!
//! This module is intentionally kept separate from the first-generation
//! scrolling descriptors.  It contains the state machines needed by
//! Flutter's tree and animated collection slivers while sharing the public
//! retained `RenderSliver` protocol.

use incular_core::{IdGenerator, time::Instant};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::{Rc, Weak},
    time::Duration,
};

use incular_animation::AnimationController;
use incular_config::{Axis, Constraints, WidgetDefaults};
use incular_scroll::{
    MeasuredExtentIndex, ScrollController, ScrollPhysics, SliverConstraints, SliverGeometry,
};

use super::internal::{
    CustomScrollView, RenderSliver, SizedBox, Sliver, SliverChildId, SliverChildLayout,
    SliverGridDelegate, SliverLayout, Widget,
};

mod animated;
mod keep_alive;
mod keep_alive_client;
mod tree_sliver;

pub(crate) use animated::AnimatedCollectionRenderSliver;
pub use animated::{
    AnimatedGrid, AnimatedGridController, AnimatedItem, AnimatedItemBuilder, AnimatedItemPhase,
    AnimatedList, AnimatedListController, AnimatedRemovedItemBuilder, SliverAnimatedGrid,
    SliverAnimatedGridController,
};
pub(crate) use keep_alive::{AutomaticKeepAliveQueue, ImplicitAutomaticKeepAlive};
pub use keep_alive::{
    AutomaticKeepAlive, KeepAlive, KeepAliveHandle, KeepAliveNotification, KeepAliveRegistry,
};
pub use keep_alive_client::{AutomaticKeepAliveClient, AutomaticKeepAliveClientController};
pub use tree_sliver::{
    TreeRowAnimation, TreeSliver, TreeSliverController, TreeSliverIndentation, TreeSliverNode,
    TreeSliverNodeId,
};
