use incular_config::Axis;
use incular_core::{Offset, Rect, time::Instant};
use incular_scroll::{SliverConstraints, SliverGeometry};

use super::sliver_paint_geometry::is_reversed;
use crate::{BorderRadiusGeometry, ClipShape, EllipticalRoundedRect};
use incular_scroll::SliverPaintBounds;

/// Controls how a sliver's clip reacts to overlapping slivers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ClipOverlapBehavior {
    /// Preserve the full clip underneath an overlapping sliver.
    None,
    /// Trim the leading edge to avoid the overlap.
    #[default]
    FollowEdge,
    /// Shift rounded corners using their straight middle span.
    PreserveShape,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum SliverClipShape {
    Rect(Rect),
    RRect(EllipticalRoundedRect),
}

impl SliverClipShape {
    fn bounds(self) -> Rect {
        match self {
            Self::Rect(rect) => rect,
            Self::RRect(rrect) => rrect.rect,
        }
    }
}

pub(super) fn sliver_clip_shape(
    constraints: SliverConstraints,
    geometry: SliverGeometry,
    bounds: &SliverPaintBounds,
    shape: SliverClipShape,
    overlap: ClipOverlapBehavior,
) -> SliverClipShape {
    let translate =
        |rect: Rect| Rect::from_origin_size(rect.origin + bounds.rect.origin, rect.size);
    match shape {
        SliverClipShape::Rect(rect) => {
            let rect = translate(rect);
            let inside = constraints.axis.main_extent(rect.size);
            SliverClipShape::Rect(intersect_leading(
                rect,
                inside,
                constraints,
                geometry,
                overlap,
            ))
        }
        SliverClipShape::RRect(rrect) => {
            let rect = translate(rrect.rect);
            let r = rrect.radii;
            let main = constraints.axis.main_extent(rect.size);
            let inside = if overlap == ClipOverlapBehavior::PreserveShape {
                match constraints.axis {
                    Axis::Horizontal => {
                        main - r.top_left.x.max(r.bottom_left.x)
                            - r.top_right.x.max(r.bottom_right.x)
                    }
                    Axis::Vertical => {
                        main - r.top_left.y.max(r.top_right.y)
                            - r.bottom_left.y.max(r.bottom_right.y)
                    }
                }
            } else {
                main
            };
            // Copy the actual radii, don't reinterpret rounded corners
            // as new insets when the leading edge moves.
            SliverClipShape::RRect(EllipticalRoundedRect::new(
                intersect_leading(rect, inside, constraints, geometry, overlap),
                r,
            ))
        }
    }
}

fn intersect_leading(
    rect: Rect,
    inside: f32,
    constraints: SliverConstraints,
    geometry: SliverGeometry,
    overlap: ClipOverlapBehavior,
) -> Rect {
    if overlap == ClipOverlapBehavior::None {
        return rect;
    }
    let flexible = (inside - geometry.max_scroll_obstruction_extent).max(0.);
    let shift = (flexible - constraints.scroll_offset).clamp(
        -flexible.min(constraints.scroll_offset),
        constraints.overlap.max(0.),
    );
    let axis = constraints.axis;
    let start = if axis.is_vertical() {
        rect.origin.y
    } else {
        rect.origin.x
    };
    let cross = if axis.is_vertical() {
        rect.origin.x
    } else {
        rect.origin.y
    };
    let end = start + axis.main_extent(rect.size);
    let (start, end) = if is_reversed(constraints) {
        (start, end.min(geometry.paint_extent - shift))
    } else {
        (start.max(shift), end)
    };
    Rect::from_origin_size(
        axis.offset(start, cross),
        axis.size((end - start).max(0.), axis.cross_extent(rect.size)),
    )
}

pub(crate) fn shape_contains(shape: &SliverClipShape, point: Offset) -> bool {
    let rect = shape.bounds();
    // Flutter's Rect and RRect reject right and bottom boundaries.
    if point.x < rect.origin.x
        || point.x >= rect.origin.x + rect.size.width
        || point.y < rect.origin.y
        || point.y >= rect.origin.y + rect.size.height
    {
        return false;
    }
    match shape {
        SliverClipShape::Rect(_) => true,
        SliverClipShape::RRect(rrect) if rrect.radii.has_elliptical_corners() => {
            rrect.contains(point)
        }
        SliverClipShape::RRect(rrect) => {
            incular_rendering::RRect::new(rrect.rect, rrect.radii.to_corner_radii()).contains(point)
        }
    }
}

use super::{Sliver, SliverChildId, SliverLayout, SliverScrollDependency, geometry::RenderSliver};
use crate::{CustomClipper, Widget, layout::basic::ClipDelegate};
use incular_config::Clip;
use incular_rendering::ClipCoverage;
use incular_scroll::ScrollController;
use std::{
    any::Any,
    cell::RefCell,
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
};

/// A rectangular clip around an entire scrollable sliver.
pub struct SliverClipRect {
    sliver: Box<dyn Sliver>,
    clip_behavior: Clip,
    clip_overlap: ClipOverlapBehavior,
    clipper: Option<ClipDelegate>,
}

impl SliverClipRect {
    #[must_use]
    pub fn new(sliver: impl Sliver + 'static) -> Self {
        Self {
            sliver: Box::new(sliver),
            clip_behavior: Clip::HardEdge,
            clip_overlap: ClipOverlapBehavior::FollowEdge,
            clipper: None,
        }
    }

    #[must_use]
    pub fn clip_behavior(mut self, behavior: Clip) -> Self {
        self.clip_behavior = behavior;
        self
    }

    #[must_use]
    pub fn clip_overlap(mut self, overlap: ClipOverlapBehavior) -> Self {
        self.clip_overlap = overlap;
        self
    }

    #[must_use]
    pub fn clipper(mut self, clipper: impl CustomClipper) -> Self {
        self.clipper = Some(ClipDelegate::new(clipper));
        self
    }
}

impl Sliver for SliverClipRect {
    fn build(&self, controller: &ScrollController) -> Widget {
        self.build_with_config(controller, Axis::Vertical, false)
    }

    fn build_with_config(
        &self,
        controller: &ScrollController,
        axis: Axis,
        reverse: bool,
    ) -> Widget {
        super::single_sliver_viewport(
            controller.clone(),
            axis,
            reverse,
            incular_scroll::ScrollPhysics::default(),
            super::DEFAULT_SLIVER_CACHE_EXTENT,
            Clip::HardEdge,
            self.create_render_sliver(controller, axis, reverse),
        )
    }

    fn create_render_sliver(
        &self,
        controller: &ScrollController,
        axis: Axis,
        reverse: bool,
    ) -> Box<dyn RenderSliver> {
        Box::new(ClipRenderSliver::new(
            self.sliver.create_render_sliver(controller, axis, reverse),
            self.clip_behavior,
            self.clip_overlap,
            self.clipper.clone(),
            None,
        ))
    }

    fn cross_axis_flex(&self) -> Option<usize> {
        self.sliver.cross_axis_flex()
    }
}

/// A rounded clip around an entire scrollable sliver.
pub struct SliverClipRRect {
    sliver: Box<dyn Sliver>,
    clip_behavior: Clip,
    clip_overlap: ClipOverlapBehavior,
    radii: BorderRadiusGeometry,
    clipper: Option<ClipDelegate>,
}

impl SliverClipRRect {
    #[must_use]
    pub fn new(sliver: impl Sliver + 'static) -> Self {
        Self {
            sliver: Box::new(sliver),
            clip_behavior: Clip::AntiAlias,
            clip_overlap: ClipOverlapBehavior::FollowEdge,
            radii: BorderRadiusGeometry::ZERO,
            clipper: None,
        }
    }

    #[must_use]
    pub fn border_radius(mut self, radius: impl Into<BorderRadiusGeometry>) -> Self {
        self.radii = radius.into();
        self
    }

    #[must_use]
    pub fn clip_behavior(mut self, behavior: Clip) -> Self {
        self.clip_behavior = behavior;
        self
    }

    #[must_use]
    pub fn clip_overlap(mut self, overlap: ClipOverlapBehavior) -> Self {
        self.clip_overlap = overlap;
        self
    }

    #[must_use]
    pub fn clipper(mut self, clipper: impl CustomClipper) -> Self {
        self.clipper = Some(ClipDelegate::new(clipper));
        self
    }
}

impl Sliver for SliverClipRRect {
    fn build(&self, controller: &ScrollController) -> Widget {
        self.build_with_config(controller, Axis::Vertical, false)
    }

    fn build_with_config(
        &self,
        controller: &ScrollController,
        axis: Axis,
        reverse: bool,
    ) -> Widget {
        super::single_sliver_viewport(
            controller.clone(),
            axis,
            reverse,
            incular_scroll::ScrollPhysics::default(),
            super::DEFAULT_SLIVER_CACHE_EXTENT,
            Clip::HardEdge,
            self.create_render_sliver(controller, axis, reverse),
        )
    }

    fn create_render_sliver(
        &self,
        controller: &ScrollController,
        axis: Axis,
        reverse: bool,
    ) -> Box<dyn RenderSliver> {
        Box::new(ClipRenderSliver::new(
            self.sliver.create_render_sliver(controller, axis, reverse),
            self.clip_behavior,
            self.clip_overlap,
            self.clipper.clone(),
            Some(self.radii),
        ))
    }

    fn cross_axis_flex(&self) -> Option<usize> {
        self.sliver.cross_axis_flex()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct ClipShapeResolver {
    constraints: SliverConstraints,
    geometry: SliverGeometry,
    bounds: SliverPaintBounds,
    radii: Option<BorderRadiusGeometry>,
    overlap: ClipOverlapBehavior,
}

impl ClipShapeResolver {
    fn approximate(self, clipper: Option<&ClipDelegate>) -> Rect {
        clipper.map_or(self.bounds.rect, |clipper| {
            let rect = clipper.approximate_clip_rect(self.bounds.size());
            Rect::from_origin_size(rect.origin + self.bounds.rect.origin, rect.size)
        })
    }

    fn resolve(self, clipper: Option<&ClipDelegate>) -> SliverClipShape {
        let local_rect = Rect::from_origin_size(Offset::ZERO, self.bounds.size());
        let explicit = clipper.map(|clipper| clipper.clip(self.bounds.size()));
        let shape = match (explicit, self.radii) {
            (Some(ClipShape::Rect(rect)), None) => SliverClipShape::Rect(rect),
            (Some(ClipShape::RRect(rrect)), Some(_)) => {
                SliverClipShape::RRect(EllipticalRoundedRect::new(rrect.rect, rrect.radii.into()))
            }
            (_, None) => SliverClipShape::Rect(local_rect),
            (_, Some(radii)) => SliverClipShape::RRect(
                radii
                    .resolve(
                        self.constraints
                            .text_direction
                            .unwrap_or(incular_config::TextDirection::Ltr),
                    )
                    .to_rounded_rect(local_rect),
            ),
        };
        sliver_clip_shape(
            self.constraints,
            self.geometry,
            &self.bounds,
            shape,
            self.overlap,
        )
    }
}

/// The same lazy shape snapshot is shared by every materialized row and
/// used by both painting and input. Reclip does not need the sliver to lay
/// its children out again.
struct CustomClipFrame {
    resolver: ClipShapeResolver,
    clipper: ClipDelegate,
    retained: RefCell<Option<(u64, SliverClipShape)>>,
    cached: RefCell<Option<(u64, SliverClipShape, Rect)>>,
}

impl CustomClipFrame {
    fn new(
        resolver: ClipShapeResolver,
        clipper: &ClipDelegate,
        retained: Option<SliverClipShape>,
    ) -> Self {
        let revision = clipper
            .reclip_signal()
            .map_or(0, |signal| signal.revision());
        Self {
            resolver,
            clipper: clipper.clone(),
            retained: RefCell::new(retained.map(|shape| (revision, shape))),
            cached: RefCell::new(None),
        }
    }

    fn revision(&self) -> u64 {
        self.clipper
            .reclip_signal()
            .map_or(0, |signal| signal.revision())
    }

    fn resolved_paint(&self) -> Option<SliverClipShape> {
        let revision = self.revision();
        self.cached
            .borrow()
            .as_ref()
            .filter(|entry| entry.0 == revision)
            .map(|entry| entry.1)
            .or_else(|| {
                self.retained
                    .borrow()
                    .as_ref()
                    .filter(|entry| entry.0 == revision)
                    .map(|entry| entry.1)
            })
    }

    fn refresh(&self) -> std::cell::Ref<'_, (u64, SliverClipShape, Rect)> {
        let revision = self.revision();
        if self
            .cached
            .borrow()
            .as_ref()
            .is_none_or(|entry| entry.0 != revision)
        {
            let adopted = self.retained.borrow_mut().take();
            let shape = adopted.filter(|(epoch, _)| *epoch == revision).map_or_else(
                || self.resolver.resolve(Some(&self.clipper)),
                |(_, shape)| shape,
            );
            let bounds = self.resolver.approximate(Some(&self.clipper));
            *self.cached.borrow_mut() = Some((revision, shape, bounds));
        }
        std::cell::Ref::map(self.cached.borrow(), |cache| {
            cache.as_ref().expect("clip resolved")
        })
    }

    fn shape(&self) -> SliverClipShape {
        self.refresh().1
    }

    fn approximate(&self) -> Rect {
        self.refresh().2
    }
}

#[derive(Clone)]
pub(crate) struct SliverClipPlacement {
    pub key: u64,
    pub shape: SliverClipShape,
    pub coverage: ClipCoverage,
    approximate: Rect,
    live: Option<Rc<CustomClipFrame>>,
    translation: Offset,
}

impl std::fmt::Debug for SliverClipPlacement {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SliverClipPlacement")
            .field("key", &self.key)
            .field("shape", &self.shape)
            .field("coverage", &self.coverage)
            .finish_non_exhaustive()
    }
}

impl PartialEq for SliverClipPlacement {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
            && self.shape == other.shape
            && self.coverage == other.coverage
            && self.approximate == other.approximate
            && match (&self.live, &other.live) {
                (Some(a), Some(b)) => Rc::ptr_eq(a, b) && self.translation == other.translation,
                (None, None) => true,
                _ => false,
            }
    }
}

pub(crate) fn next_sliver_clip_key() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

impl SliverClipPlacement {
    pub(crate) fn hard_rect(key: u64, rect: Rect) -> Self {
        Self {
            key,
            shape: SliverClipShape::Rect(rect),
            coverage: ClipCoverage::HardEdge,
            approximate: rect,
            live: None,
            translation: Offset::ZERO,
        }
    }

    pub(crate) fn resolved_shape(&self) -> SliverClipShape {
        self.live.as_ref().map_or(self.shape, |live| {
            translate_shape(&live.shape(), self.translation)
        })
    }

    pub(crate) fn approximate_rect(&self) -> Rect {
        self.live.as_ref().map_or(self.approximate, |live| {
            let rect = live.approximate();
            Rect::from_origin_size(rect.origin + self.translation, rect.size)
        })
    }

    pub(crate) fn in_parent_space(&self, origin: Offset) -> Self {
        Self {
            shape: translate_shape(&self.resolved_shape(), origin),
            live: None,
            translation: Offset::ZERO,
            ..self.clone()
        }
    }

    pub(crate) fn dependency(&self) -> Option<incular_core::reactivity::DependencySource> {
        Some(self.live.as_ref()?.clipper.reclip_signal()?.source())
    }
}

pub(super) struct ClipRenderSliver {
    pub inner: std::cell::RefCell<Box<dyn RenderSliver>>,
    key: u64,
    behavior: Clip,
    overlap: ClipOverlapBehavior,
    clipper: Option<ClipDelegate>,
    radii: Option<BorderRadiusGeometry>,
    cached_custom: Option<Rc<CustomClipFrame>>,
}

impl ClipRenderSliver {
    fn new(
        inner: Box<dyn RenderSliver>,
        behavior: Clip,
        overlap: ClipOverlapBehavior,
        clipper: Option<ClipDelegate>,
        radii: Option<BorderRadiusGeometry>,
    ) -> Self {
        Self {
            inner: std::cell::RefCell::new(inner),
            key: next_sliver_clip_key(),
            behavior,
            overlap,
            clipper,
            radii,
            cached_custom: None,
        }
    }
}

impl RenderSliver for ClipRenderSliver {
    fn visit_item_slivers(
        &self,
        place: super::ItemSliverPlace,
        visit: &mut dyn FnMut(&Rc<super::ItemSliver>, super::ItemSliverPlace),
    ) {
        self.inner.borrow().visit_item_slivers(place, visit);
    }

    fn packed_grids(&self, out: &mut Vec<super::PackedGridReport>) {
        self.inner.borrow().packed_grids(out);
    }

    fn has_open_trailing_extent(&self) -> bool {
        self.inner.borrow().has_open_trailing_extent()
    }

    fn append_padding_hit_path(
        &self,
        child: SliverChildId,
        path: &mut Vec<super::SliverPaddingExtents>,
    ) {
        if let Ok(inner) = self.inner.try_borrow() {
            inner.append_padding_hit_path(child, path);
        }
    }

    fn perform_layout(&mut self, constraints: SliverConstraints) -> SliverLayout {
        let inner = self.inner.get_mut();
        let mut layout = inner.perform_layout(constraints);
        if self.behavior == Clip::None
            || layout.children.is_empty()
            || layout.geometry.scroll_offset_correction.is_some()
        {
            return layout;
        }
        let geometry = layout.geometry;
        let Some(bounds) = SliverPaintBounds::new(
            constraints,
            geometry,
            inner.reported_cross_axis_extent(),
            inner.has_open_trailing_extent(),
        ) else {
            return layout;
        };
        let resolver = ClipShapeResolver {
            constraints,
            geometry,
            bounds,
            radii: self.radii,
            overlap: self.overlap,
        };
        let live = if let Some(clipper) = self.clipper.as_ref() {
            if self
                .cached_custom
                .as_ref()
                .is_none_or(|frame| frame.resolver != resolver)
            {
                self.cached_custom = Some(Rc::new(CustomClipFrame::new(resolver, clipper, None)));
            }
            self.cached_custom.clone()
        } else {
            None
        };
        // The default needs no callback. Custom geometry is resolved only
        // from the committed paint scope or a hit/semantics query, never
        // from this provisional extent-measurement pass.
        let shape = resolver.resolve(None);
        let approximate = resolver.approximate(None);
        let coverage = match self.behavior {
            Clip::None => unreachable!(),
            Clip::HardEdge => ClipCoverage::HardEdge,
            Clip::AntiAlias => ClipCoverage::AntiAlias,
            Clip::AntiAliasWithSaveLayer => ClipCoverage::AntiAliasWithSaveLayer,
        };
        for child in &mut layout.children {
            let mut main = child.offset - f64::from(constraints.scroll_offset);
            if child.placement == super::SliverChildPlacement::Pinned {
                main = main.max(0.);
            }
            if is_reversed(constraints) {
                main = f64::from(geometry.paint_extent) - main - f64::from(child.extent);
            }
            let origin = constraints.axis.offset(main as f32, child.cross_offset);
            let translation = Offset::ZERO - origin;
            let placement = SliverClipPlacement {
                key: self.key,
                shape: translate_shape(&shape, translation),
                coverage,
                approximate: Rect::from_origin_size(
                    approximate.origin + translation,
                    approximate.size,
                ),
                live: live.clone(),
                translation,
            };
            child.widget = child
                .widget
                .clone()
                .with_sliver_layer(super::sliver_layer::SliverLayerPlacement::Clip(placement));
        }
        layout
    }

    fn scroll_layout_dependency(&self) -> SliverScrollDependency {
        if self.behavior == Clip::None {
            self.inner.borrow().scroll_layout_dependency()
        } else {
            SliverScrollDependency::ScrollOffset
        }
    }

    fn reported_cross_axis_extent(&self) -> Option<f32> {
        self.inner.borrow().reported_cross_axis_extent()
    }

    fn child_count(&self) -> Option<usize> {
        self.inner.borrow().child_count()
    }

    fn set_child_extent(&mut self, child: SliverChildId, extent: f32) -> bool {
        self.inner.get_mut().set_child_extent(child, extent)
    }

    fn invalidate_child_measurement(&mut self, child: SliverChildId) {
        self.inner.get_mut().invalidate_child_measurement(child);
    }

    fn update_child_retention(
        &mut self,
        child: SliverChildId,
        tile: Option<usize>,
        source: super::SliverKeepAliveSource,
        keep: bool,
    ) -> bool {
        self.inner
            .get_mut()
            .update_child_retention(child, tile, source, keep)
    }

    fn reveal_child(
        &mut self,
        child: SliverChildId,
        rect: Rect,
        options: &crate::ShowOnScreen,
    ) -> Option<Rect> {
        self.inner.get_mut().reveal_child(child, rect, options)
    }

    fn revision(&self) -> u64 {
        self.inner.borrow().revision()
    }

    fn tick(&mut self, now: Instant) -> bool {
        self.inner.get_mut().tick(now)
    }

    fn is_animating(&self) -> bool {
        self.inner.borrow().is_animating()
    }

    fn set_reduced_motion(&mut self, reduced: bool) {
        self.inner.get_mut().set_reduced_motion(reduced);
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}

impl super::layout::SingleInnerSliver for ClipRenderSliver {
    fn adopt_outer_state(&mut self, previous: &mut Self) {
        if self.radii.is_some() == previous.radii.is_some() {
            self.key = previous.key;
        }
        if self.behavior == previous.behavior
            && self.overlap == previous.overlap
            && self.radii == previous.radii
            && let (Some(next), Some(old), Some(cached)) = (
                self.clipper.as_ref(),
                previous.clipper.as_ref(),
                previous.cached_custom.as_ref(),
            )
            && !next.reclips_from(old)
        {
            self.cached_custom = Some(Rc::new(CustomClipFrame::new(
                cached.resolver,
                next,
                cached.resolved_paint(),
            )));
        }
    }

    fn inner_cell(&mut self) -> &std::cell::RefCell<Box<dyn RenderSliver>> {
        &self.inner
    }
}

pub(crate) fn translate_shape(shape: &SliverClipShape, delta: Offset) -> SliverClipShape {
    let translate = |rect: Rect| Rect::from_origin_size(rect.origin + delta, rect.size);
    match shape {
        SliverClipShape::Rect(rect) => SliverClipShape::Rect(translate(*rect)),
        SliverClipShape::RRect(rrect) => SliverClipShape::RRect(EllipticalRoundedRect::new(
            translate(rrect.rect),
            rrect.radii,
        )),
    }
}
