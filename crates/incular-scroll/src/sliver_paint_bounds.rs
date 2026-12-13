//! The maximum rectangle a sliver paints, shared by painted sliver
//! decorations and clips.

use incular_core::{Rect, Size};

use crate::{SliverConstraints, SliverGeometry, SliverGrowthDirection};

/// Full sliver paint bounds, including its cached offscreen extent, in the
/// physical coordinate space of its render sliver.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SliverPaintBounds {
    /// The maximum paint rectangle (Flutter `RenderSliver.getMaxPaintRect`).
    pub rect: Rect,
    /// Distance from the maximum rectangle's leading edge to its visible
    /// paint origin, in logical scroll direction. Pinning can cap this.
    logical_leading: f32,
}

impl SliverPaintBounds {
    /// Resolves the bounds from a sliver's layout, with the cross extent
    /// it reports, if any. An `open_trailing_extent` list paints up to its
    /// cache end rather than its finite seek estimate. `None` when nothing
    /// can paint.
    #[must_use]
    pub fn new(
        constraints: SliverConstraints,
        geometry: SliverGeometry,
        reported_cross_extent: Option<f32>,
        open_trailing_extent: bool,
    ) -> Option<Self> {
        // An open list may retain a finite seek estimate in its geometry,
        // but that estimate is not a paint boundary.
        let main = if open_trailing_extent || geometry.max_paint_extent.is_infinite() {
            constraints.scroll_offset + geometry.cache_extent + constraints.cache_origin
        } else {
            geometry.max_paint_extent
        };
        if main <= 0. || !main.is_finite() {
            return None;
        }
        let cross = reported_cross_extent.unwrap_or(constraints.cross_axis_extent);
        let size = constraints.axis.size(main, cross);
        let logical_leading = constraints.scroll_offset.clamp(
            0.,
            (geometry.scroll_extent - geometry.max_scroll_obstruction_extent).max(0.),
        );
        let physical_origin =
            if constraints.normalized_growth_direction() == SliverGrowthDirection::Reverse {
                // Match RenderSliver.getMaxPaintRect: the physical reverse axis
                // starts at the far edge of the *currently painted* extent.
                geometry.paint_extent + logical_leading - main
            } else {
                -logical_leading
            };
        Some(Self {
            rect: Rect::from_origin_size(constraints.axis.offset(physical_origin, 0.), size),
            logical_leading,
        })
    }

    /// The size of [`Self::rect`].
    #[must_use]
    pub fn size(&self) -> Size {
        self.rect.size
    }

    /// The scroll offset of the content at the rectangle's leading edge.
    #[must_use]
    pub fn content_offset(&self, constraints: SliverConstraints) -> f32 {
        constraints.scroll_offset - self.logical_leading
    }
}
