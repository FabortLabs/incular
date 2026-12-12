//! Coordinate conversion shared by painted sliver decorations and clips.

use incular_scroll::{SliverConstraints, SliverGrowthDirection};

pub(super) fn is_reversed(constraints: SliverConstraints) -> bool {
    constraints.normalized_growth_direction() == SliverGrowthDirection::Reverse
}
