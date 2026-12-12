//! Cylindrical fixed-extent wheel scrolling.
//!
//! This module follows Flutter's `RenderListWheelViewport` coordinate model:
//! children are laid out in a flat, fixed-extent list, painted through a
//! perspective cylindrical projection, and hit-tested by inverting the exact
//! transform used for painting. The controller's logical offset is therefore
//! still useful to sliver and scroll notification code.

use crate::util::same_rc;
use std::{cell::Cell, collections::HashMap, f32::consts::FRAC_PI_2, ops::Range, rc::Rc};

use incular_config::{Axis, Clip, Constraints};
use incular_core::{Offset, Rect, Size};
use incular_scroll::{
    MetricWriteError, ScrollController, ScrollNotificationSubscription, ScrollNotificationType,
    ScrollPhysics, SliverConstraints, ViewportMetricsUpdate,
};

/// Why a wheel configuration value was rejected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum WheelConfigError {
    /// The diameter ratio was not finite and positive.
    InvalidDiameterRatio,
    /// The perspective was not finite and within `(0, 0.01]`.
    InvalidPerspective,
    /// The off-axis fraction was not finite.
    InvalidOffAxisFraction,
    /// The squeeze was not finite and positive.
    InvalidSqueeze,
    /// The item extent was not finite and positive.
    InvalidItemExtent,
    /// The magnification was not finite and positive.
    InvalidMagnification,
    /// The center opacity was outside `0.0..=1.0`.
    InvalidOpacity,
    /// Outside-viewport rendering was combined with a clip other than `Clip::None`.
    ClipWithOutsideViewport,
}

impl std::fmt::Display for WheelConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::InvalidDiameterRatio => "wheel diameter ratio must be finite and positive",
            Self::InvalidPerspective => "wheel perspective must be finite and within (0, 0.01]",
            Self::InvalidOffAxisFraction => "wheel off-axis fraction must be finite",
            Self::InvalidSqueeze => "wheel squeeze must be finite and positive",
            Self::InvalidItemExtent => "wheel item extent must be finite and positive",
            Self::InvalidMagnification => "wheel magnification must be finite and positive",
            Self::InvalidOpacity => "wheel center opacity must be within 0..=1",
            Self::ClipWithOutsideViewport => {
                "rendering children outside the viewport requires Clip::None"
            }
        })
    }
}

impl std::error::Error for WheelConfigError {}

/// How a fixed-extent wheel reports selection changes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChangeReportingBehavior {
    /// Report as soon as the rounded selected index changes.
    #[default]
    OnScrollUpdate,
    /// Report only when the retained scroll activity ends, or when a
    /// headless viewport is explicitly settled.
    OnScrollEnd,
}

/// Owned by a mounted scroll view, not by the controller. A headless or
/// renderer-only viewport retains its existing explicit reporting path.
#[derive(Default)]
pub(crate) struct WheelSelectionReporter {
    last_reported: Option<i128>,
    binding: Option<WheelSelectionBinding>,
}

#[derive(Clone)]
enum WheelSelectionCallback {
    Unsigned(Rc<dyn Fn(usize)>),
    Signed(Rc<dyn Fn(i64)>, Option<usize>),
}

impl WheelSelectionCallback {
    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Unsigned(a), Self::Unsigned(b)) => Rc::ptr_eq(a, b),
            (Self::Signed(a, count_a), Self::Signed(b, count_b)) => {
                count_a == count_b && Rc::ptr_eq(a, b)
            }
            _ => false,
        }
    }

    fn report(&self, logical: i128) {
        match self {
            Self::Unsigned(callback) => callback(logical as usize),
            Self::Signed(callback, count) => {
                let displayed = match count {
                    Some(0) => return,
                    Some(count) => logical.rem_euclid(*count as i128),
                    None => logical,
                };
                callback(displayed as i64);
            }
        }
    }
}

struct WheelSelectionBinding {
    controller: ScrollController,
    trigger: ScrollNotificationType,
    item_extent: f32,
    count: Option<usize>,
    callback: WheelSelectionCallback,
    last_reported: Rc<Cell<Option<i128>>>,
    _listener: ScrollNotificationSubscription,
}

impl WheelSelectionReporter {
    pub(crate) fn sync<T>(&mut self, viewport: &ListWheelViewport<T>) {
        let trigger = match viewport.change_reporting_behavior {
            ChangeReportingBehavior::OnScrollUpdate => ScrollNotificationType::Update,
            ChangeReportingBehavior::OnScrollEnd => ScrollNotificationType::End,
        };
        let signed = viewport.signed_builder.is_some();
        let (count, callback) = if signed {
            (
                None,
                viewport.signed_selection_callback.clone().map(|callback| {
                    WheelSelectionCallback::Signed(callback, viewport.signed_loop_count)
                }),
            )
        } else {
            (
                viewport.resolved_child_count(),
                viewport
                    .on_selected_item_changed
                    .clone()
                    .map(WheelSelectionCallback::Unsigned),
            )
        };
        let item_extent = viewport.item_extent;
        if self.binding.as_ref().is_some_and(|binding| {
            binding.controller == viewport.controller
                && binding.trigger == trigger
                && binding.count == count
                && binding.item_extent == item_extent
                && callback
                    .as_ref()
                    .is_some_and(|callback| binding.callback.same(callback))
        }) {
            return;
        }
        if let Some(previous) = self.binding.take() {
            self.last_reported = previous.last_reported.get();
        }
        if self.last_reported.is_none() {
            self.last_reported = Some(if signed {
                i128::from(viewport.controller.signed_fixed_initial_item().unwrap_or(0))
            } else {
                viewport.controller.fixed_initial_item().unwrap_or(0) as i128
            });
        }
        let Some(callback) = callback else {
            return;
        };
        let last_reported = Rc::new(Cell::new(self.last_reported));
        let subscription = viewport.controller.add_viewport_notification_listener({
            let last_reported = last_reported.clone();
            let callback = callback.clone();
            move |notification| {
                if notification.depth != 0 || notification.kind != trigger {
                    return false;
                }
                let metrics = notification.metrics;
                let index = if signed {
                    let pixels = metrics
                        .pixels
                        .clamp(metrics.min_scroll_extent, metrics.max_scroll_extent);
                    Some(i128::from(
                        (f64::from(pixels) / f64::from(item_extent)).round() as i64,
                    ))
                } else {
                    wheel_selected_index(metrics.pixels, item_extent, count)
                        .map(|index| index as i128)
                };
                // Deduplicate by physical row, not the repeated label of a
                // looping delegate. Jumping a full turn is a real change.
                if let Some(index) = index
                    && last_reported.replace(Some(index)) != Some(index)
                {
                    callback.report(index);
                }
                false
            }
        });
        self.binding = Some(WheelSelectionBinding {
            controller: viewport.controller.clone(),
            trigger,
            item_extent,
            count,
            callback,
            last_reported,
            _listener: subscription,
        });
    }
}

fn wheel_selected_index(offset: f32, item_extent: f32, count: Option<usize>) -> Option<usize> {
    let rounded = (offset.max(0.0) / item_extent).round() as usize;
    count.map_or(Some(rounded), |count| {
        (count > 0).then(|| rounded.min(count - 1))
    })
}

/// A child source for a wheel viewport.
pub enum WheelChildDelegate<T> {
    /// A finite, eagerly available child list.
    Children(Vec<T>),
    /// A lazily built source. `None` from the builder terminates an unknown
    /// child range at that index.
    Builder {
        /// Exact count when known; `None` represents a lazy/unknown tail.
        child_count: Option<usize>,
        /// Child builder.
        builder: Rc<dyn Fn(usize) -> Option<T>>,
    },
}

impl<T: Clone> Clone for WheelChildDelegate<T> {
    fn clone(&self) -> Self {
        match self {
            Self::Children(children) => Self::Children(children.clone()),
            Self::Builder {
                child_count,
                builder,
            } => Self::Builder {
                child_count: *child_count,
                builder: builder.clone(),
            },
        }
    }
}

impl<T> WheelChildDelegate<T> {
    /// Creates a finite eager delegate.
    #[must_use]
    pub fn children(children: Vec<T>) -> Self {
        Self::Children(children)
    }

    /// Creates a builder delegate.
    #[must_use]
    pub fn builder(
        child_count: Option<usize>,
        builder: impl Fn(usize) -> Option<T> + 'static,
    ) -> Self {
        Self::Builder {
            child_count,
            builder: Rc::new(builder),
        }
    }

    /// Returns the known child count, if the delegate has one.
    #[must_use]
    pub fn child_count(&self) -> Option<usize> {
        match self {
            Self::Children(children) => Some(children.len()),
            Self::Builder { child_count, .. } => *child_count,
        }
    }
}

/// A compact column-major 4×4 matrix used by the wheel's perspective layer.
///
/// `WheelMatrix` intentionally lives in the widgets crate because the normal
/// retained tree only needs affine transforms; wheel hit testing needs the
/// perspective transform as well as its inverse.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WheelMatrix {
    /// Column-major matrix entries, matching Flutter's `Matrix4` indexing.
    pub values: [f32; 16],
}

impl WheelMatrix {
    /// Returns the identity matrix.
    #[must_use]
    pub const fn identity() -> Self {
        Self {
            values: [
                1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
            ],
        }
    }

    /// Multiplies two matrices using column vectors.
    #[must_use]
    pub fn multiply(self, rhs: Self) -> Self {
        let mut result = [0.0; 16];
        for row in 0..4 {
            for column in 0..4 {
                result[column * 4 + row] = (0..4)
                    .map(|index| self.get(row, index) * rhs.get(index, column))
                    .sum();
            }
        }
        Self { values: result }
    }

    /// Returns a translation matrix.
    #[must_use]
    pub fn translation(x: f32, y: f32, z: f32) -> Self {
        let mut result = Self::identity();
        result.values[12] = x;
        result.values[13] = y;
        result.values[14] = z;
        result
    }

    /// Returns an x-axis rotation matrix.
    #[must_use]
    pub fn rotation_x(angle: f32) -> Self {
        let (sin, cos) = angle.sin_cos();
        Self {
            values: [
                1.0, 0.0, 0.0, 0.0, 0.0, cos, sin, 0.0, 0.0, -sin, cos, 0.0, 0.0, 0.0, 0.0, 1.0,
            ],
        }
    }

    /// Returns a y-axis rotation matrix.
    #[must_use]
    pub fn rotation_y(angle: f32) -> Self {
        let (sin, cos) = angle.sin_cos();
        Self {
            values: [
                cos, 0.0, -sin, 0.0, 0.0, 1.0, 0.0, 0.0, sin, 0.0, cos, 0.0, 0.0, 0.0, 0.0, 1.0,
            ],
        }
    }

    /// Returns a uniform scale matrix.
    #[must_use]
    pub fn scale(value: f32) -> Self {
        Self {
            values: [
                value, 0.0, 0.0, 0.0, 0.0, value, 0.0, 0.0, 0.0, 0.0, value, 0.0, 0.0, 0.0, 0.0,
                1.0,
            ],
        }
    }

    /// Returns the cylindrical perspective matrix used by Flutter's
    /// `createCylindricalProjectionTransform`.
    #[must_use]
    pub fn cylindrical_projection(
        radius: f32,
        angle: f32,
        perspective: f32,
        horizontal: bool,
    ) -> Self {
        let mut result = Self::identity();
        result.set(3, 2, -perspective);
        result.set(2, 3, -radius);
        result.set(3, 3, perspective * radius + 1.0);
        let rotation = if horizontal {
            Self::rotation_y(angle)
        } else {
            Self::rotation_x(angle)
        };
        result.multiply(rotation.multiply(Self::translation(0.0, 0.0, radius)))
    }

    /// Transforms and perspective-divides a point on the child plane.
    #[must_use]
    pub fn project_point(self, point: Offset) -> Option<WheelProjectedPoint> {
        let x = self.get(0, 0) * point.x + self.get(0, 1) * point.y + self.get(0, 3);
        let y = self.get(1, 0) * point.x + self.get(1, 1) * point.y + self.get(1, 3);
        let w = self.get(3, 0) * point.x + self.get(3, 1) * point.y + self.get(3, 3);
        (w.is_finite() && w.abs() > f32::EPSILON && x.is_finite() && y.is_finite()).then(|| {
            WheelProjectedPoint {
                point: Offset::new(x / w, y / w),
                w,
            }
        })
    }

    /// Maps a projected point back to the child plane for hit testing.
    #[must_use]
    pub fn inverse_transform_point(self, point: Offset) -> Option<Offset> {
        let matrix = incular_core::Matrix4::from_columns(self.values.map(f64::from));
        let local = matrix.unproject_xy_plane(incular_core::Point64::new(
            f64::from(point.x),
            f64::from(point.y),
        ))?;
        let (x, y) = (local.x as f32, local.y as f32);
        (x.is_finite() && y.is_finite()).then_some(Offset::new(x, y))
    }

    /// Computes a general 4×4 inverse for a perspective transform.
    #[must_use]
    pub fn inverse(self) -> Option<Self> {
        let mut augmented = [[0.0; 8]; 4];
        for (row, augmented_row) in augmented.iter_mut().enumerate() {
            for (column, value) in augmented_row.iter_mut().take(4).enumerate() {
                *value = self.get(row, column);
            }
            augmented_row[row + 4] = 1.0;
        }
        for pivot in 0..4 {
            let mut pivot_row = pivot;
            for row in (pivot + 1)..4 {
                if augmented[row][pivot].abs() > augmented[pivot_row][pivot].abs() {
                    pivot_row = row;
                }
            }
            if augmented[pivot_row][pivot].abs() <= 1.0e-7 {
                return None;
            }
            augmented.swap(pivot, pivot_row);
            let divisor = augmented[pivot][pivot];
            for value in &mut augmented[pivot] {
                *value /= divisor;
            }
            let normalized_pivot = augmented[pivot];
            for (row, augmented_row) in augmented.iter_mut().enumerate() {
                if row == pivot {
                    continue;
                }
                let factor = augmented_row[pivot];
                for (value, normalized) in augmented_row.iter_mut().zip(normalized_pivot.iter()) {
                    *value -= factor * *normalized;
                }
            }
        }
        let mut values = [0.0; 16];
        for row in 0..4 {
            for column in 0..4 {
                values[column * 4 + row] = augmented[row][column + 4];
            }
        }
        Some(Self { values })
    }

    fn get(self, row: usize, column: usize) -> f32 {
        self.values[column * 4 + row]
    }

    fn set(&mut self, row: usize, column: usize, value: f32) {
        self.values[column * 4 + row] = value;
    }
}

/// A perspective-divided wheel point, retaining its homogeneous `w` value for
/// diagnostics and paint culling.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WheelProjectedPoint {
    /// The 2D projected point.
    pub point: Offset,
    /// Homogeneous divisor before perspective division.
    pub w: f32,
}

/// The geometric parameters of a cylindrical wheel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WheelProjection {
    /// Cylinder diameter divided by viewport height.
    pub diameter_ratio: f32,
    /// Perspective entry, constrained to Flutter's safe `0..=0.01` range.
    pub perspective: f32,
    /// Horizontal displacement of the cylinder center as a fraction of width.
    pub off_axis_fraction: f32,
    /// Layout-to-cylinder compression factor.
    pub squeeze: f32,
}

impl Default for WheelProjection {
    fn default() -> Self {
        Self {
            diameter_ratio: 2.0,
            perspective: 0.003,
            off_axis_fraction: 0.0,
            squeeze: 1.0,
        }
    }
}

impl WheelProjection {
    /// Creates validated projection parameters.
    ///
    /// # Panics
    ///
    /// Panics unless `diameter_ratio` and `squeeze` are finite and positive,
    /// `perspective` is finite and within `(0, 0.01]`, and `off_axis_fraction`
    /// is finite. Use [`Self::try_new`] to handle invalid values.
    #[must_use]
    pub fn new(
        diameter_ratio: f32,
        perspective: f32,
        off_axis_fraction: f32,
        squeeze: f32,
    ) -> Self {
        Self::try_new(diameter_ratio, perspective, off_axis_fraction, squeeze)
            .expect("wheel projection parameters must be valid; use try_new")
    }

    /// Creates validated projection parameters, or reports the first invalid
    /// one.
    ///
    /// # Errors
    ///
    /// Returns the [`WheelConfigError`] variant naming the invalid parameter.
    pub fn try_new(
        diameter_ratio: f32,
        perspective: f32,
        off_axis_fraction: f32,
        squeeze: f32,
    ) -> Result<Self, WheelConfigError> {
        if !(diameter_ratio.is_finite() && diameter_ratio > 0.0) {
            return Err(WheelConfigError::InvalidDiameterRatio);
        }
        if !(perspective.is_finite() && perspective > 0.0 && perspective <= 0.01) {
            return Err(WheelConfigError::InvalidPerspective);
        }
        if !off_axis_fraction.is_finite() {
            return Err(WheelConfigError::InvalidOffAxisFraction);
        }
        if !(squeeze.is_finite() && squeeze > 0.0) {
            return Err(WheelConfigError::InvalidSqueeze);
        }
        Ok(Self {
            diameter_ratio,
            perspective,
            off_axis_fraction,
            squeeze,
        })
    }

    /// Cylinder radius in viewport coordinates.
    #[must_use]
    pub fn radius(self, size: Size) -> f32 {
        size.height * self.diameter_ratio * 0.5
    }

    /// Maximum visible cylinder angle, matching Flutter's diameter-ratio
    /// branch for narrow cylinders.
    #[must_use]
    pub fn max_visible_radian(self) -> f32 {
        if self.diameter_ratio < 1.0 {
            FRAC_PI_2
        } else {
            (1.0 / self.diameter_ratio).asin()
        }
    }

    /// Leading flat-list margin that centers the first and final items.
    #[must_use]
    pub fn top_scroll_margin(self, size: Size, item_extent: f32) -> f32 {
        -size.height * 0.5 + item_extent * 0.5
    }

    /// Converts a flat painting y-coordinate to a cylinder angle.
    #[must_use]
    pub fn angle_for(self, untransformed_center_y: f32, viewport_height: f32) -> f32 {
        let fractional_y = untransformed_center_y / viewport_height;
        -(fractional_y - 0.5) * 2.0 * self.max_visible_radian() / self.squeeze
    }

    /// Builds the centered cylindrical transform for one child.
    #[must_use]
    pub fn transform_for(
        self,
        size: Size,
        angle: f32,
        use_magnifier: bool,
        magnification: f32,
        centered_item: bool,
    ) -> WheelMatrix {
        let center = Offset::new(
            size.width * 0.5 * (-self.off_axis_fraction * 2.0 + 1.0),
            size.height * 0.5,
        );
        if use_magnifier && centered_item {
            // The magnified strip is flat, not a zoom of the cylinder.
            // Applying even a zero-angle camera shears the full 3D matrix.
            return WheelMatrix::translation(center.x, center.y, 0.0)
                .multiply(WheelMatrix::scale(magnification))
                .multiply(WheelMatrix::translation(-center.x, -center.y, 0.0));
        }
        if angle == 0. {
            // On the centered plane the camera preserves points exactly.
            // Cancel its depth translations algebraically so f32 rounding
            // cannot leave a small X/Y shift from conjugating the origin.
            let mut centered = WheelMatrix::identity();
            centered.values[8] = -center.x * self.perspective;
            centered.values[9] = -center.y * self.perspective;
            centered.values[11] = -self.perspective;
            return centered;
        }
        WheelMatrix::translation(center.x, center.y, 0.0)
            .multiply(WheelMatrix::cylindrical_projection(
                self.radius(size),
                angle,
                self.perspective,
                false,
            ))
            .multiply(WheelMatrix::translation(-center.x, -center.y, 0.0))
    }
}

pub(crate) struct WheelBandPaint {
    pub(crate) projection: WheelProjection,
    pub(crate) magnification: f32,
    pub(crate) opacity: f32,
}

/// A laid-out and transformed wheel child.
pub struct WheelChildLayout<T, I = usize> {
    /// Logical child index.
    pub index: I,
    /// Child value supplied by the delegate.
    pub child: T,
    /// Flat-list layout origin before scroll and projection.
    pub layout_offset: Offset,
    /// Flat-list rectangle after scroll but before projection.
    pub untransformed_rect: Rect,
    /// Cylindrical angle in radians.
    pub angle: f32,
    /// Maps flat viewport coordinates on the child plane to the projection.
    pub transform: WheelMatrix,
    /// Axis-aligned projected paint bounds.
    pub projected_rect: Rect,
    /// Opacity after over/under-center policy.
    pub opacity: f32,
    /// Whether this child is eligible for paint in the current viewport.
    pub visible: bool,
    /// Whether this is the selected center item.
    pub in_center: bool,
}

impl<T, I> WheelChildLayout<T, I> {
    pub(crate) fn faces_viewer(&self) -> bool {
        wheel_angle_faces_viewer(self.angle)
    }
}

fn wheel_angle_faces_viewer(angle: f32) -> bool {
    angle.abs() <= FRAC_PI_2
}

pub(super) struct WheelRowGeometry {
    pub(super) size: Size,
    pub(super) item_extent: f32,
    pub(super) scroll_offset: f32,
    pub(super) projection: WheelProjection,
    pub(super) magnifier: Option<f32>,
    pub(super) off_center_opacity: f32,
    pub(super) outside_viewport: bool,
}

impl WheelRowGeometry {
    pub(super) fn child<T, I>(
        &self,
        index: I,
        child: T,
        child_size: Size,
        item_offset: f32,
        in_center: bool,
    ) -> WheelChildLayout<T, I> {
        let top_margin = self
            .projection
            .top_scroll_margin(self.size, self.item_extent);
        let x = (self.size.width - child_size.width).max(0.) * 0.5;
        let y = item_offset - top_margin - self.scroll_offset;
        let angle = self
            .projection
            .angle_for(y + self.item_extent * 0.5, self.size.height);
        let transform = if let Some(scale) = self.magnifier.filter(|_| in_center) {
            self.projection
                .transform_for(self.size, 0., true, scale, true)
        } else {
            // The cylinder rotates a row placed at its center plane.
            // Translating by the row's existing offset twice shifts it.
            self.projection
                .transform_for(self.size, angle, false, 1., false)
                .multiply(WheelMatrix::translation(0., -top_margin - y, 0.))
        };
        let untransformed_rect = Rect::from_origin_size(Offset::new(x, y), child_size);
        let projected_rect = projected_rect(transform, child_size, x, y)
            .unwrap_or_else(|| Rect::from_origin_size(Offset::ZERO, Size::ZERO));
        let viewport = Rect::from_origin_size(Offset::ZERO, self.size);
        WheelChildLayout {
            index,
            child,
            layout_offset: Offset::new(x, item_offset),
            untransformed_rect,
            angle,
            transform,
            projected_rect,
            opacity: if in_center {
                1.
            } else {
                self.off_center_opacity
            },
            visible: wheel_angle_faces_viewer(angle)
                && (self.outside_viewport || projected_rect.intersects(viewport)),
            in_center,
        }
    }
}

/// The result of a wheel layout pass.
pub struct WheelLayout<T> {
    /// Viewport size used by the pass.
    pub size: Size,
    /// Controller revision consumed by the pass, sampled immediately after
    /// the offset read. Pre-read bumps from range clamping or deferred
    /// jumps are represented in the window; later user-callback mutations
    /// are not, so retained owners must acknowledge this stamp rather than
    /// the live revision.
    pub controller_revision: u64,
    /// Logical target range queried from the delegate.
    pub target_range: Range<usize>,
    /// Children in paint order.
    pub children: Vec<WheelChildLayout<T>>,
    /// Rounded fixed-extent selection.
    pub selected_index: Option<usize>,
    /// Maximum logical scroll offset.
    pub max_scroll_extent: f32,
    /// Sliver-compatible one-axis constraints for integration with the
    /// existing viewport protocol.
    pub sliver_constraints: SliverConstraints,
}

impl<T> WheelLayout<T> {
    /// Hit-tests transformed children from front to back.
    #[must_use]
    pub fn hit_test(&self, point: Offset) -> Option<usize> {
        hit_wheel_children(&self.children, point)
    }
}

pub(super) fn hit_wheel_children<T, I: Copy>(
    children: &[WheelChildLayout<T, I>],
    point: Offset,
) -> Option<I> {
    for child in children.iter().rev() {
        if !child.visible {
            continue;
        }
        let Some(local) = child.transform.inverse_transform_point(point) else {
            continue;
        };
        if child.untransformed_rect.contains(local) {
            return Some(child.index);
        }
    }
    None
}

/// Fixed-extent wheel viewport state and layout algorithm.
pub struct ListWheelViewport<T> {
    controller: ScrollController,
    physics: ScrollPhysics,
    item_extent: f32,
    projection: WheelProjection,
    magnification: f32,
    use_magnifier: bool,
    over_under_center_opacity: f32,
    render_children_outside_viewport: bool,
    clip_behavior: Clip,
    delegate: WheelChildDelegate<T>,
    signed_builder: Option<Rc<dyn Fn(i64) -> Option<T>>>,
    signed_selection_callback: Option<Rc<dyn Fn(i64)>>,
    signed_loop_count: Option<usize>,
    // Keep descriptor identity (including a missing child) for each visited
    // index. Only the small active layout window has mounted render nodes.
    built_children: HashMap<usize, Option<T>>,
    detected_child_count: Option<usize>,
    change_reporting_behavior: ChangeReportingBehavior,
    on_selected_item_changed: Option<Rc<dyn Fn(usize)>>,
    last_selected_index: Option<usize>,
}

/// Immutable list-wheel configuration captured by the declarative widget
/// layer. The retained tree owns the mutable [`ListWheelViewport`] instantiated
/// from this snapshot.
#[doc(hidden)]
#[derive(Clone)]
pub struct WheelViewportConfig<T> {
    controller: ScrollController,
    pub(crate) restoration_id: Option<incular_core::RestorationKey>,
    pub(crate) restoration_bucket: Option<incular_core::RestorationScope>,
    physics: ScrollPhysics,
    item_extent: f32,
    projection: WheelProjection,
    magnification: f32,
    use_magnifier: bool,
    over_under_center_opacity: f32,
    render_children_outside_viewport: bool,
    clip_behavior: Clip,
    hit_test_behavior: crate::HitTestBehavior,
    delegate: WheelChildDelegate<T>,
    signed_builder: Option<Rc<dyn Fn(i64) -> Option<T>>>,
    signed_selection_callback: Option<Rc<dyn Fn(i64)>>,
    signed_loop_count: Option<usize>,
    change_reporting_behavior: ChangeReportingBehavior,
    on_selected_item_changed: Option<Rc<dyn Fn(usize)>>,
}

impl<T: std::fmt::Debug> std::fmt::Debug for WheelViewportConfig<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WheelViewportConfig")
            .field("controller", &self.controller)
            .field("physics", &self.physics)
            .field("item_extent", &self.item_extent)
            .field("projection", &self.projection)
            .field("magnification", &self.magnification)
            .field("use_magnifier", &self.use_magnifier)
            .field(
                "render_children_outside_viewport",
                &self.render_children_outside_viewport,
            )
            .field("clip_behavior", &self.clip_behavior)
            .field("hit_test_behavior", &self.hit_test_behavior)
            .finish_non_exhaustive()
    }
}

impl<T: PartialEq> PartialEq for WheelViewportConfig<T> {
    fn eq(&self, other: &Self) -> bool {
        self.controller == other.controller
            && self.restoration_id == other.restoration_id
            && self.restoration_bucket == other.restoration_bucket
            && self.physics == other.physics
            && self.item_extent == other.item_extent
            && self.projection == other.projection
            && self.magnification == other.magnification
            && self.use_magnifier == other.use_magnifier
            && self.over_under_center_opacity == other.over_under_center_opacity
            && self.render_children_outside_viewport == other.render_children_outside_viewport
            && self.clip_behavior == other.clip_behavior
            && self.hit_test_behavior == other.hit_test_behavior
            && wheel_delegate_eq(&self.delegate, &other.delegate)
            && same_rc(&self.signed_builder, &other.signed_builder)
            && same_rc(
                &self.signed_selection_callback,
                &other.signed_selection_callback,
            )
            && self.signed_loop_count == other.signed_loop_count
            && self.change_reporting_behavior == other.change_reporting_behavior
            && same_rc(
                &self.on_selected_item_changed,
                &other.on_selected_item_changed,
            )
    }
}

fn wheel_delegate_eq<T: PartialEq>(
    left: &WheelChildDelegate<T>,
    right: &WheelChildDelegate<T>,
) -> bool {
    match (left, right) {
        (WheelChildDelegate::Children(left), WheelChildDelegate::Children(right)) => left == right,
        _ => same_wheel_builder(left, right),
    }
}

fn same_wheel_builder<T>(left: &WheelChildDelegate<T>, right: &WheelChildDelegate<T>) -> bool {
    match (left, right) {
        (
            WheelChildDelegate::Builder {
                child_count: left_count,
                builder: left_builder,
            },
            WheelChildDelegate::Builder {
                child_count: right_count,
                builder: right_builder,
            },
        ) => left_count == right_count && Rc::ptr_eq(left_builder, right_builder),
        _ => false,
    }
}

impl<T> ListWheelViewport<T> {
    /// Creates a wheel with Flutter's default diameter ratio, perspective, and
    /// clamping/fixed-extent physics.
    ///
    /// # Panics
    ///
    /// Panics unless `item_extent` is finite and positive. Use
    /// [`Self::try_new`] to handle invalid extents.
    #[must_use]
    pub fn new(
        controller: ScrollController,
        item_extent: f32,
        delegate: WheelChildDelegate<T>,
    ) -> Self {
        Self::try_new(controller, item_extent, delegate)
            .expect("item extent must be finite and positive; use try_new")
    }

    /// Creates a wheel like [`Self::new`], or reports an invalid item extent.
    ///
    /// # Errors
    ///
    /// Returns [`WheelConfigError::InvalidItemExtent`] unless `item_extent`
    /// is finite and positive.
    pub fn try_new(
        controller: ScrollController,
        item_extent: f32,
        delegate: WheelChildDelegate<T>,
    ) -> Result<Self, WheelConfigError> {
        if !(item_extent.is_finite() && item_extent > 0.0) {
            return Err(WheelConfigError::InvalidItemExtent);
        }
        Ok(Self {
            controller,
            physics: ScrollPhysics::clamping().fixed_extent_snapping(item_extent),
            item_extent,
            projection: WheelProjection::default(),
            magnification: 1.0,
            use_magnifier: false,
            over_under_center_opacity: 1.0,
            render_children_outside_viewport: false,
            clip_behavior: Clip::None,
            delegate,
            signed_builder: None,
            signed_selection_callback: None,
            signed_loop_count: None,
            built_children: HashMap::new(),
            detected_child_count: None,
            change_reporting_behavior: ChangeReportingBehavior::OnScrollUpdate,
            on_selected_item_changed: None,
            last_selected_index: None,
        })
    }

    /// Creates a viewport using a newly allocated controller.
    ///
    /// # Panics
    ///
    /// Panics unless `item_extent` is finite and positive. Use
    /// [`Self::try_new`] to handle invalid extents.
    #[must_use]
    pub fn with_new_controller(item_extent: f32, delegate: WheelChildDelegate<T>) -> Self {
        Self::new(ScrollController::new(), item_extent, delegate)
    }

    /// Returns the controller.
    #[must_use]
    pub fn controller(&self) -> ScrollController {
        self.controller.clone()
    }

    /// Returns the physics applied to extent publication.
    #[must_use]
    pub(crate) fn physics(&self) -> ScrollPhysics {
        self.physics
    }

    pub(crate) fn item_extent(&self) -> f32 {
        self.item_extent
    }

    pub(crate) fn into_retained_config(self) -> WheelViewportConfig<T> {
        WheelViewportConfig {
            controller: self.controller,
            restoration_id: None,
            restoration_bucket: None,
            physics: self.physics,
            item_extent: self.item_extent,
            projection: self.projection,
            magnification: self.magnification,
            use_magnifier: self.use_magnifier,
            over_under_center_opacity: self.over_under_center_opacity,
            render_children_outside_viewport: self.render_children_outside_viewport,
            clip_behavior: self.clip_behavior,
            hit_test_behavior: crate::HitTestBehavior::DeferToChild,
            delegate: self.delegate,
            signed_builder: self.signed_builder,
            signed_selection_callback: self.signed_selection_callback,
            signed_loop_count: self.signed_loop_count,
            change_reporting_behavior: self.change_reporting_behavior,
            on_selected_item_changed: self.on_selected_item_changed,
        }
    }

    /// Sets wheel projection and magnifier properties.
    pub fn set_projection(&mut self, projection: WheelProjection) {
        self.projection = projection;
    }

    /// Sets magnifier behavior.
    ///
    /// # Panics
    ///
    /// Panics unless `magnification` is finite and positive. Use
    /// [`Self::try_set_magnifier`] to handle invalid values.
    pub fn set_magnifier(&mut self, enabled: bool, magnification: f32) {
        self.try_set_magnifier(enabled, magnification)
            .expect("magnification must be finite and positive; use try_set_magnifier");
    }

    /// Sets magnifier behavior, or reports an invalid magnification.
    ///
    /// # Errors
    ///
    /// Returns [`WheelConfigError::InvalidMagnification`] unless
    /// `magnification` is finite and positive.
    pub fn try_set_magnifier(
        &mut self,
        enabled: bool,
        magnification: f32,
    ) -> Result<(), WheelConfigError> {
        if !(magnification.is_finite() && magnification > 0.0) {
            return Err(WheelConfigError::InvalidMagnification);
        }
        self.use_magnifier = enabled;
        self.magnification = magnification;
        Ok(())
    }

    /// Sets opacity for non-center children.
    ///
    /// # Panics
    ///
    /// Panics unless `opacity` is within `0.0..=1.0`. Use
    /// [`Self::try_set_over_under_center_opacity`] to handle invalid values.
    pub fn set_over_under_center_opacity(&mut self, opacity: f32) {
        self.try_set_over_under_center_opacity(opacity)
            .expect("opacity must be within 0..=1; use try_set_over_under_center_opacity");
    }

    pub(crate) fn band_paint(&self) -> Option<WheelBandPaint> {
        (self.use_magnifier || self.over_under_center_opacity < 1.).then_some(WheelBandPaint {
            projection: self.projection,
            magnification: self.magnification,
            opacity: self.over_under_center_opacity,
        })
    }

    /// Sets opacity for non-center children, or reports an invalid opacity.
    ///
    /// # Errors
    ///
    /// Returns [`WheelConfigError::InvalidOpacity`] unless `opacity` is
    /// within `0.0..=1.0`.
    pub fn try_set_over_under_center_opacity(
        &mut self,
        opacity: f32,
    ) -> Result<(), WheelConfigError> {
        if !(0.0..=1.0).contains(&opacity) {
            return Err(WheelConfigError::InvalidOpacity);
        }
        self.over_under_center_opacity = opacity;
        Ok(())
    }

    /// Enables eager outside-viewport child rendering and chooses clipping.
    ///
    /// # Panics
    ///
    /// Panics when `outside_viewport` is set with a clip other than
    /// [`Clip::None`]. Use [`Self::try_set_rendering_policy`] to handle the
    /// inconsistent combination.
    pub fn set_rendering_policy(&mut self, outside_viewport: bool, clip_behavior: Clip) {
        self.try_set_rendering_policy(outside_viewport, clip_behavior)
            .expect("outside-viewport rendering requires Clip::None; use try_set_rendering_policy");
    }

    /// Enables eager outside-viewport child rendering and chooses clipping,
    /// or reports an inconsistent combination.
    ///
    /// # Errors
    ///
    /// Returns [`WheelConfigError::ClipWithOutsideViewport`] when
    /// `outside_viewport` is set with a clip other than [`Clip::None`].
    pub fn try_set_rendering_policy(
        &mut self,
        outside_viewport: bool,
        clip_behavior: Clip,
    ) -> Result<(), WheelConfigError> {
        if outside_viewport && clip_behavior != Clip::None {
            return Err(WheelConfigError::ClipWithOutsideViewport);
        }
        self.render_children_outside_viewport = outside_viewport;
        self.clip_behavior = clip_behavior;
        Ok(())
    }

    /// Sets the physics used for direct scroll deltas and settle operations.
    pub fn set_physics(&mut self, physics: ScrollPhysics) {
        self.physics = physics;
    }

    /// Sets selection callback behavior.
    pub fn set_selection_callback(
        &mut self,
        behavior: ChangeReportingBehavior,
        callback: Option<impl Fn(usize) + 'static>,
    ) {
        self.change_reporting_behavior = behavior;
        self.on_selected_item_changed =
            callback.map(|callback| Rc::new(callback) as Rc<dyn Fn(usize)>);
    }

    /// Returns the currently rounded item index, bounded by a finite delegate.
    #[must_use]
    pub fn selected_item(&self) -> Option<usize> {
        self.selected_item_for_offset(self.controller.offset())
    }

    /// Applies one logical scroll delta through the configured physics.
    pub fn apply_delta(&self, delta: f32) -> incular_scroll::ScrollDelta {
        self.controller.apply_physics(self.physics, delta)
    }

    /// Jumps to an item, retaining a deferred request until the first layout
    /// establishes the scroll range.
    pub fn jump_to_item(&self, index: usize) -> bool {
        let target = index as f32 * self.item_extent;
        if self.controller.max_offset() == 0.0 && target > 0.0 {
            self.controller.deferred_jump_to(target)
        } else {
            self.controller.jump_to(target)
        }
    }

    /// Snaps the controller to the nearest fixed-extent item and reports an
    /// end-of-scroll selection when configured to do so.
    pub fn settle(&mut self) -> Option<usize> {
        let selected = self.selected_item_for_offset(self.controller.offset());
        if let Some(index) = selected {
            let _ = self.controller.jump_to(index as f32 * self.item_extent);
            self.report_selection(index, true);
        }
        selected
    }

    /// Performs a layout pass using full-width children, publishing
    /// through the checked unattached path: succeeds only while no
    /// viewport owns the controller, failing without mutating anything
    /// otherwise. Retained viewports publish through their attachment
    /// instead (see the tree's wheel preparation).
    pub fn layout(&mut self, size: Size) -> Result<WheelLayout<T>, MetricWriteError>
    where
        T: Clone,
    {
        self.layout_with_measure(size, |_, constraints| constraints.biggest())
    }

    /// Performs a layout pass with a child measurement callback, under
    /// the same checked-publication rule as [`layout`](Self::layout).
    /// Authority is validated before the tail runs, so a rejection
    /// happens before selection callbacks, measurements, or any other
    /// observable side effect.
    pub fn layout_with_measure(
        &mut self,
        size: Size,
        measure: impl Fn(&T, Constraints) -> Size,
    ) -> Result<WheelLayout<T>, MetricWriteError>
    where
        T: Clone,
    {
        let max_scroll_extent = self.max_scroll_extent();
        let update = |max| {
            ViewportMetricsUpdate::with_axis(
                max + size.height,
                size.height,
                Axis::Vertical,
                false,
                self.physics,
            )
            .with_fixed_item_extent(self.item_extent)
        };
        // Validate ownership before consulting the delegate or measuring.
        let estimated = update(max_scroll_extent);
        self.controller.try_publish_viewport_metrics(estimated)?;
        let layout = self.layout_with_offset(
            size,
            &measure,
            self.controller.offset(),
            self.controller.revision(),
            false,
        );
        let layout = if layout.max_scroll_extent != max_scroll_extent {
            let mut measured = estimated;
            measured.content = layout.max_scroll_extent + size.height;
            self.controller.try_publish_viewport_metrics(measured)?;
            self.layout_with_offset(
                size,
                measure,
                self.controller.offset(),
                self.controller.revision(),
                false,
            )
        } else {
            layout
        };
        if self.last_selected_index.is_none() {
            self.last_selected_index = layout.selected_index;
        }
        self.report_selection_if_needed(layout.selected_index);
        Ok(layout)
    }

    /// Lays out children from an already-published offset. The single
    /// tail behind every publication path — checked headless and
    /// lease-driven retained — so both share identical child
    /// measurement, selection, and reporting behavior.
    pub(crate) fn layout_with_offset(
        &mut self,
        size: Size,
        measure: impl Fn(&T, Constraints) -> Size,
        scroll_offset: f32,
        consumed_revision: u64,
        report_selection: bool,
    ) -> WheelLayout<T>
    where
        T: Clone,
    {
        let visible_height = f64::from(size.height)
            * f64::from(self.projection.squeeze)
            * if self.render_children_outside_viewport {
                2.0
            } else {
                1.0
            };
        let extent = f64::from(self.item_extent);
        let first_visible_offset = f64::from(scroll_offset) + extent * 0.5 - visible_height * 0.5;
        let last_visible_offset = first_visible_offset + visible_height;
        let mut first_index = floor_to_index(first_visible_offset / extent);
        let mut last_index = floor_to_index(last_visible_offset / extent);
        // Only an exact contact at the exclusive end is outside. Applying
        // an epsilon here drops rows with a real (but tiny) visible overlap.
        if last_index as f64 * extent == last_visible_offset {
            last_index = last_index.saturating_sub(1);
        }
        let child_count = self.resolved_child_count();
        if let Some(count) = child_count {
            if count == 0 {
                first_index = 0;
                last_index = 0;
            } else {
                first_index = first_index.min(count - 1);
                last_index = last_index.min(count - 1);
            }
        }
        let target_range = if child_count == Some(0) || last_index < first_index {
            first_index..first_index
        } else {
            first_index..last_index.saturating_add(1)
        };
        let geometry = WheelRowGeometry {
            size,
            item_extent: self.item_extent,
            scroll_offset,
            projection: self.projection,
            magnifier: self.use_magnifier.then_some(self.magnification),
            off_center_opacity: self.over_under_center_opacity,
            outside_viewport: self.render_children_outside_viewport,
        };
        let selected_index = self.selected_item_for_offset(scroll_offset);
        let mut children = Vec::with_capacity(target_range.len());
        let constraints = Constraints::new(0., size.width, self.item_extent, self.item_extent);
        for index in target_range.clone() {
            let Some(child) = self.cached_child(index) else {
                self.discover_trailing_count(index);
                break;
            };
            let child_size = constraints.constrain(measure(&child, constraints));
            children.push(geometry.child(
                index,
                child,
                child_size,
                index as f32 * self.item_extent,
                selected_index == Some(index),
            ));
        }
        // Flutter seeds `_lastReportedItemIndex` with the initial item, so the
        // item the wheel starts on is not reported as a change at mount.
        if report_selection {
            if self.last_selected_index.is_none() {
                self.last_selected_index = selected_index;
            }
            self.report_selection_if_needed(selected_index);
        }
        WheelLayout {
            size,
            controller_revision: consumed_revision,
            target_range,
            children,
            selected_index,
            max_scroll_extent: self.max_scroll_extent(),
            sliver_constraints: SliverConstraints::new(
                Axis::Vertical,
                false,
                scroll_offset,
                0.0,
                0.0,
                size.height,
                size.width,
                size.height,
                size.height,
                0.0,
            ),
        }
    }

    fn cached_child(&mut self, index: usize) -> Option<T>
    where
        T: Clone,
    {
        match &self.delegate {
            WheelChildDelegate::Children(children) => children.get(index).cloned(),
            WheelChildDelegate::Builder { builder, .. } => self
                .built_children
                .entry(index)
                .or_insert_with(|| builder(index))
                .clone(),
        }
    }

    fn discover_trailing_count(&mut self, missing: usize)
    where
        T: Clone,
    {
        if self.resolved_child_count().is_some() {
            return;
        }
        if missing == 0
            || self
                .built_children
                .get(&(missing - 1))
                .is_some_and(Option::is_some)
        {
            self.detected_child_count = Some(missing);
            return;
        }
        // A direct jump can first ask for a missing index well after
        // the actual end. Locate the first absent index without sweeping
        // the entire skipped range. Lazy children form a prefix.
        let (mut low, mut high) = (0, missing);
        while low < high {
            let middle = low + (high - low) / 2;
            if self.cached_child(middle).is_some() {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        self.detected_child_count = Some(low);
    }

    fn resolved_child_count(&self) -> Option<usize> {
        self.delegate.child_count().or(self.detected_child_count)
    }

    pub(crate) fn max_scroll_extent(&self) -> f32 {
        match self.resolved_child_count() {
            Some(0) => 0.0,
            Some(count) => count.saturating_sub(1) as f32 * self.item_extent,
            None => f32::INFINITY,
        }
    }

    fn selected_item_for_offset(&self, offset: f32) -> Option<usize> {
        wheel_selected_index(offset, self.item_extent, self.resolved_child_count())
    }

    fn report_selection_if_needed(&mut self, selected: Option<usize>) {
        if self.change_reporting_behavior == ChangeReportingBehavior::OnScrollUpdate
            && let Some(index) = selected
        {
            self.report_selection(index, false);
        }
    }

    fn report_selection(&mut self, index: usize, force: bool) {
        if !force && self.last_selected_index == Some(index) {
            return;
        }
        self.last_selected_index = Some(index);
        if let Some(callback) = &self.on_selected_item_changed {
            callback(index);
        }
    }
}

impl<T: Clone> WheelViewportConfig<T> {
    pub(crate) fn scroll_interaction(&self) -> (&ScrollController, ScrollPhysics) {
        (&self.controller, self.physics)
    }

    pub(crate) const fn clip_behavior(&self) -> Clip {
        self.clip_behavior
    }

    pub(crate) fn clips_layout(&self, layout: &WheelLayout<T>) -> bool {
        let first_y = -self
            .projection
            .top_scroll_margin(layout.size, self.item_extent)
            - layout.sliver_constraints.scroll_offset;
        // The clip predicate uses the delegate's estimate, not a position
        // limit inferred from a missing row during layout.
        let estimated_max = if self.delegate.child_count().is_none() {
            f32::INFINITY
        } else {
            layout.max_scroll_extent
        };
        !layout.children.is_empty()
            && (first_y < 0. || layout.size.height < first_y + estimated_max + self.item_extent)
    }

    pub(crate) const fn hit_test_behavior(&self) -> crate::HitTestBehavior {
        self.hit_test_behavior
    }

    /// Revision of the shared scroll controller. The retained tree polls
    /// this before layout (like sliver viewports) so an externally driven
    /// jump, settle, or drag re-prepares the materialized child window.
    pub(crate) fn controller_revision(&self) -> u64 {
        self.controller.revision()
    }

    pub(crate) fn instantiate(&self) -> ListWheelViewport<T> {
        ListWheelViewport {
            controller: self.controller.clone(),
            physics: self.physics,
            item_extent: self.item_extent,
            projection: self.projection,
            magnification: self.magnification,
            use_magnifier: self.use_magnifier,
            over_under_center_opacity: self.over_under_center_opacity,
            render_children_outside_viewport: self.render_children_outside_viewport,
            clip_behavior: self.clip_behavior,
            delegate: self.delegate.clone(),
            signed_builder: self.signed_builder.clone(),
            signed_selection_callback: self.signed_selection_callback.clone(),
            signed_loop_count: self.signed_loop_count,
            built_children: HashMap::new(),
            detected_child_count: None,
            change_reporting_behavior: self.change_reporting_behavior,
            on_selected_item_changed: self.on_selected_item_changed.clone(),
            last_selected_index: None,
        }
    }

    pub(crate) fn create_or_update_signed_model(
        &self,
        current: &mut Option<Box<super::SignedWheelViewport<T>>>,
    ) {
        let Some(builder) = &self.signed_builder else {
            *current = None;
            return;
        };
        if let Some(current) = current {
            current.update_shared(
                &self.controller,
                self.item_extent,
                self.physics,
                self.projection,
                builder,
            );
        } else {
            *current = Some(Box::new(super::SignedWheelViewport::with_shared(
                self.controller.clone(),
                self.item_extent,
                self.physics,
                self.projection,
                builder.clone(),
            )));
        }
    }

    pub(crate) fn update_runtime(&self, viewport: &mut ListWheelViewport<T>) {
        let mut next = self.instantiate();
        next.last_selected_index = viewport.last_selected_index;
        if same_wheel_builder(&self.delegate, &viewport.delegate) {
            next.built_children = std::mem::take(&mut viewport.built_children);
            next.detected_child_count = viewport.detected_child_count;
        }
        *viewport = next;
    }
}

/// A convenience wrapper corresponding to Flutter's `ListWheelScrollView`.
pub struct ListWheelScrollView<T> {
    viewport: ListWheelViewport<T>,
    hit_test_behavior: crate::HitTestBehavior,
    restoration_id: Option<incular_core::RestorationKey>,
}

impl<T> ListWheelScrollView<T> {
    /// Creates a wheel scroll view from an existing controller and delegate.
    #[must_use]
    pub fn new(
        controller: ScrollController,
        item_extent: f32,
        delegate: WheelChildDelegate<T>,
    ) -> Self {
        let mut viewport = ListWheelViewport::new(controller, item_extent, delegate);
        // An ordinary Flutter ScrollController leaves intermediate pixels
        // idle unless explicit snapping physics are supplied. Starting a
        // ballistic here would both move the wheel and block its child hits.
        if viewport.controller.signed_fixed_initial_item().is_none() {
            viewport.physics = ScrollPhysics::clamping();
        }
        // Flutter's ListWheelScrollView defaults to Clip.hardEdge, while the
        // RenderListWheelViewport it wraps defaults to Clip.none.
        viewport.clip_behavior = Clip::HardEdge;
        Self {
            viewport,
            hit_test_behavior: crate::HitTestBehavior::Opaque,
            restoration_id: None,
        }
    }

    /// Creates the ordinary wheel from a concrete list of children.
    #[must_use]
    pub fn from_children(
        controller: ScrollController,
        item_extent: f32,
        children: impl IntoIterator<Item = T>,
    ) -> Self {
        Self::new(
            controller,
            item_extent,
            WheelChildDelegate::children(children.into_iter().collect()),
        )
    }

    /// Creates the wheel with an explicit child delegate.
    #[must_use]
    pub fn use_delegate(
        controller: ScrollController,
        item_extent: f32,
        delegate: WheelChildDelegate<T>,
    ) -> Self {
        Self::new(controller, item_extent, delegate)
    }

    /// Saves the wheel's pixel offset in the nearest restoration scope.
    #[must_use]
    pub fn restoration_id(mut self, id: impl Into<String>) -> Self {
        self.restoration_id = incular_core::RestorationKey::new(id).ok();
        self
    }

    pub(super) fn from_signed_parts(
        controller: ScrollController,
        item_extent: f32,
        physics: ScrollPhysics,
        projection: WheelProjection,
        builder: Rc<dyn Fn(i64) -> Option<T>>,
        selection: super::signed_wheel::SignedWheelSelection,
    ) -> Self {
        let mut view = Self::new(
            controller,
            item_extent,
            WheelChildDelegate::children(Vec::new()),
        );
        view.viewport.physics = physics;
        view.viewport.projection = projection;
        view.viewport.signed_builder = Some(builder);
        view.viewport.change_reporting_behavior = selection.behavior;
        view.viewport.signed_selection_callback = selection.callback;
        view.viewport.signed_loop_count = selection.loop_count;
        view
    }

    /// Returns the viewport model for configuration and layout.
    #[must_use]
    pub fn viewport(&self) -> &ListWheelViewport<T> {
        &self.viewport
    }

    /// Returns the mutable viewport model.
    pub fn viewport_mut(&mut self) -> &mut ListWheelViewport<T> {
        &mut self.viewport
    }

    /// Sets the scroll surface's hit policy, which defaults to opaque.
    #[must_use]
    pub fn hit_test_behavior(mut self, behavior: crate::HitTestBehavior) -> Self {
        self.hit_test_behavior = behavior;
        self
    }

    pub(crate) fn into_retained_config(self) -> WheelViewportConfig<T> {
        let mut config = self.viewport.into_retained_config();
        config.hit_test_behavior = self.hit_test_behavior;
        config.restoration_id = self.restoration_id;
        config
    }

    /// Lays out the wheel, under the same checked-publication rule as
    /// the viewport's [`layout`](ListWheelViewport::layout).
    pub fn layout(&mut self, size: Size) -> Result<WheelLayout<T>, MetricWriteError>
    where
        T: Clone,
    {
        self.viewport.layout(size)
    }
}

/// A controller that exposes fixed-extent item operations over an ordinary
/// [`ScrollController`].
#[derive(Clone, Debug)]
pub struct FixedExtentScrollController {
    controller: ScrollController,
    initial_item: usize,
    debug_label: Option<Rc<str>>,
}

impl std::fmt::Display for FixedExtentScrollController {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FixedExtentScrollController")?;
        if let Some(label) = self.debug_label() {
            write!(f, "({label})")?;
        }
        Ok(())
    }
}

impl Default for FixedExtentScrollController {
    /// Matches Flutter's `FixedExtentScrollController()`, whose `initialItem`
    /// defaults to zero.
    fn default() -> Self {
        Self::new(0)
    }
}

impl FixedExtentScrollController {
    /// Creates a controller that reports `initial_item` until a wheel extent
    /// is established.
    #[must_use]
    pub fn new(initial_item: usize) -> Self {
        let controller = ScrollController::new().with_fixed_initial_item(initial_item, None);
        Self {
            controller,
            initial_item,
            debug_label: None,
        }
    }

    /// Creates a controller and records an initial item using a known extent.
    ///
    /// # Panics
    ///
    /// Panics unless `item_extent` is finite and positive. Use
    /// [`Self::try_with_item_extent`] to handle invalid extents.
    #[must_use]
    pub fn with_item_extent(initial_item: usize, item_extent: f32) -> Self {
        Self::try_with_item_extent(initial_item, item_extent)
            .expect("item extent must be finite and positive; use try_with_item_extent")
    }

    /// Creates a controller and records an initial item using a known extent,
    /// or reports an invalid extent.
    ///
    /// # Errors
    ///
    /// Returns [`WheelConfigError::InvalidItemExtent`] unless `item_extent`
    /// is finite and positive.
    pub fn try_with_item_extent(
        initial_item: usize,
        item_extent: f32,
    ) -> Result<Self, WheelConfigError> {
        if !(item_extent.is_finite() && item_extent > 0.0) {
            return Err(WheelConfigError::InvalidItemExtent);
        }
        let controller =
            ScrollController::new().with_fixed_initial_item(initial_item, Some(item_extent));
        Ok(Self {
            controller,
            initial_item,
            debug_label: None,
        })
    }

    /// Enables or disables restoring this wheel's offset from page storage.
    #[must_use]
    pub fn with_keep_scroll_offset(mut self, keep: bool) -> Self {
        self.controller = self.controller.with_keep_scroll_offset(keep);
        self
    }

    /// Observes a successfully attached fixed-extent scroll position.
    #[must_use]
    pub fn with_on_attach(mut self, callback: impl Fn(&ScrollController) + 'static) -> Self {
        self.controller = self.controller.with_on_attach(callback);
        self
    }

    /// Observes a fixed-extent scroll position being detached.
    #[must_use]
    pub fn with_on_detach(mut self, callback: impl Fn(&ScrollController) + 'static) -> Self {
        self.controller = self.controller.with_on_detach(callback);
        self
    }

    /// Adds a label for identifying the controller in diagnostics.
    #[must_use]
    pub fn with_debug_label(mut self, label: impl Into<Rc<str>>) -> Self {
        self.debug_label = Some(label.into());
        self
    }

    /// Returns the optional label displayed by the controller.
    #[must_use]
    pub fn debug_label(&self) -> Option<&str> {
        self.debug_label.as_deref()
    }

    /// Returns the wrapped controller.
    #[must_use]
    pub fn controller(&self) -> ScrollController {
        self.controller.clone()
    }

    /// Returns the configured initial item.
    #[must_use]
    pub fn initial_item(&self) -> usize {
        self.initial_item
    }

    /// Returns the rounded selected item for `item_extent`.
    #[must_use]
    pub fn selected_item(&self, item_extent: f32) -> usize {
        if self.controller.content_extent() == 0.0 {
            return self.initial_item;
        }
        (self.controller.offset().max(0.0) / item_extent.max(f32::EPSILON)).round() as usize
    }

    /// Animates to an item using the attached wheel's measured item extent.
    /// An unattached, unmeasured wheel completes immediately without moving.
    pub fn animate_to_item(
        &self,
        index: usize,
        duration: std::time::Duration,
        curve: incular_animation::Curve,
    ) -> incular_scroll::ScrollAnimationCompletion {
        let Some(extent) = self.controller.attached_fixed_item_extent() else {
            return incular_scroll::ScrollAnimationCompletion::ready();
        };
        self.controller
            .animate_to_completion(index as f32 * extent, duration, curve)
    }

    /// Jumps to a fixed-extent item.
    pub fn jump_to_item(&self, index: usize, item_extent: f32) -> bool {
        let target = index as f32 * item_extent;
        if self.controller.max_offset() == 0.0 && target > 0.0 {
            self.controller.deferred_jump_to(target)
        } else {
            self.controller.jump_to(target)
        }
    }
}

fn floor_to_index(value: f64) -> usize {
    if !value.is_finite() || value <= 0.0 {
        0
    } else {
        value.floor() as usize
    }
}

fn projected_rect(transform: WheelMatrix, child_size: Size, x: f32, y: f32) -> Option<Rect> {
    let corners = [
        Offset::new(x, y),
        Offset::new(x + child_size.width, y),
        Offset::new(x, y + child_size.height),
        Offset::new(x + child_size.width, y + child_size.height),
    ];
    let mut projected = corners
        .into_iter()
        .filter_map(|corner| transform.project_point(corner));
    let first = projected.next()?.point;
    let (mut left, mut right, mut top, mut bottom) = (first.x, first.x, first.y, first.y);
    for point in projected.map(|point| point.point) {
        left = left.min(point.x);
        right = right.max(point.x);
        top = top.min(point.y);
        bottom = bottom.max(point.y);
    }
    (left.is_finite() && right.is_finite() && top.is_finite() && bottom.is_finite()).then(|| {
        Rect::from_origin_size(
            Offset::new(left, top),
            Size::new((right - left).max(0.0), (bottom - top).max(0.0)),
        )
    })
}
