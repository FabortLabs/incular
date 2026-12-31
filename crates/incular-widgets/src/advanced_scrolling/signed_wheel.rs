//! Signed fixed-extent geometry for a lazy, contiguous wheel delegate.

use std::{collections::HashMap, rc::Rc};

use incular_config::{Axis, Constraints};
use incular_core::{Offset, Size};
use incular_scroll::{
    MetricWriteError, ScrollBounds, ScrollController, ScrollPhysics, ViewportMetricsUpdate,
};

use super::wheel::{
    ChangeReportingBehavior, ListWheelScrollView, WheelChildLayout, WheelProjection,
    WheelRowGeometry, hit_wheel_children,
};

/// Measured children of a signed wheel, in ascending logical index order.
pub struct SignedWheelLayout<T> {
    pub size: Size,
    pub offset: f32,
    pub(crate) controller_revision: u64,
    pub selected_index: Option<i64>,
    pub min_scroll_extent: f32,
    pub max_scroll_extent: f32,
    pub children: Vec<WheelChildLayout<T, i64>>,
}

impl<T> SignedWheelLayout<T> {
    /// Hit-tests the projected children from front to back.
    #[must_use]
    pub fn hit_test(&self, point: Offset) -> Option<i64> {
        hit_wheel_children(&self.children, point)
    }
}

#[derive(Default)]
pub(super) struct SignedWheelSelection {
    pub(super) behavior: ChangeReportingBehavior,
    pub(super) callback: Option<Rc<dyn Fn(i64)>>,
    pub(super) loop_count: Option<usize>,
}

/// A signed lazy wheel, usable as a headless model or converted to a widget.
/// A delegate supplies one
/// contiguous interval around the initial item, and returns `None` just
/// beyond either end. Both ends can stay open indefinitely.
pub struct SignedWheelViewport<T> {
    controller: ScrollController,
    item_extent: f32,
    physics: ScrollPhysics,
    projection: WheelProjection,
    builder: Rc<dyn Fn(i64) -> Option<T>>,
    cache: HashMap<i64, Option<T>>,
    known_valid: Option<i64>,
    empty: bool,
    first: Option<i64>,
    last: Option<i64>,
    selection: SignedWheelSelection,
}

impl<T: Clone> SignedWheelViewport<T> {
    /// Starts from the signed item. Independent of the size of a jump, only
    /// rows in the destination window are measured.
    ///
    /// # Panics
    ///
    /// Panics unless the item extent is finite and positive.
    #[must_use]
    pub fn new(
        initial_item: i64,
        item_extent: f32,
        builder: impl Fn(i64) -> Option<T> + 'static,
    ) -> Self {
        Self::with_shared(
            ScrollController::new().with_signed_fixed_initial_item(initial_item, None),
            item_extent,
            ScrollPhysics::clamping().fixed_extent_snapping(item_extent),
            WheelProjection::default(),
            Rc::new(builder),
        )
    }

    /// Repeats a finite list in both directions. Negative positions wrap
    /// from the end of the list while the logical index stays signed.
    ///
    /// # Panics
    ///
    /// Panics unless the item extent is finite and positive.
    #[must_use]
    pub fn looping(initial_item: i64, item_extent: f32, children: Vec<T>) -> Self
    where
        T: 'static,
    {
        let count = children.len();
        let mut wheel = Self::new(initial_item, item_extent, move |index| {
            (count != 0)
                .then(|| i128::from(index).rem_euclid(count as i128) as usize)
                .and_then(|index| children.get(index).cloned())
        });
        wheel.selection.loop_count = Some(count);
        wheel
    }

    /// Reports selection changes after mounting. Looping delegates report
    /// the index in the repeated list; the controller still reports the
    /// signed logical position on the wheel. Initial layout is silent.
    pub fn set_selection_callback(
        &mut self,
        behavior: ChangeReportingBehavior,
        callback: Option<impl Fn(i64) + 'static>,
    ) {
        self.selection.behavior = behavior;
        self.selection.callback = callback.map(|callback| Rc::new(callback) as Rc<dyn Fn(i64)>);
    }

    pub(super) fn with_shared(
        controller: ScrollController,
        item_extent: f32,
        physics: ScrollPhysics,
        projection: WheelProjection,
        builder: Rc<dyn Fn(i64) -> Option<T>>,
    ) -> Self {
        assert!(item_extent.is_finite() && item_extent > 0.);
        Self {
            controller,
            item_extent,
            physics,
            projection,
            builder,
            cache: HashMap::new(),
            known_valid: None,
            empty: false,
            first: None,
            last: None,
            selection: SignedWheelSelection::default(),
        }
    }

    #[must_use]
    pub fn controller(&self) -> ScrollController {
        self.controller.clone()
    }

    pub fn set_projection(&mut self, projection: WheelProjection) {
        self.projection = projection;
    }

    pub(super) fn update_shared(
        &mut self,
        controller: &ScrollController,
        item_extent: f32,
        physics: ScrollPhysics,
        projection: WheelProjection,
        builder: &Rc<dyn Fn(i64) -> Option<T>>,
    ) {
        if !Rc::ptr_eq(&self.builder, builder) {
            *self = Self::with_shared(
                controller.clone(),
                item_extent,
                physics,
                projection,
                builder.clone(),
            );
        } else {
            self.controller = controller.clone();
            self.item_extent = item_extent;
            self.physics = physics;
            self.projection = projection;
        }
    }

    /// Measures a signed window like the unsigned wheel's headless API.
    /// Unknown ends are refined only when the builder confirms a boundary.
    ///
    /// # Errors
    ///
    /// Returns a metric write error if another viewport owns this position.
    pub fn layout_with_measure(
        &mut self,
        size: Size,
        measure: impl Fn(&T, Constraints) -> Size,
    ) -> Result<SignedWheelLayout<T>, MetricWriteError> {
        self.layout_with_publisher(size, measure, |controller, update, bounds| {
            controller.try_publish_viewport_metrics_with_bounds(update, bounds)
        })
    }

    pub(crate) fn layout_with_publisher(
        &mut self,
        size: Size,
        measure: impl Fn(&T, Constraints) -> Size,
        mut publish: impl FnMut(
            &ScrollController,
            ViewportMetricsUpdate,
            ScrollBounds,
        ) -> Result<(), MetricWriteError>,
    ) -> Result<SignedWheelLayout<T>, MetricWriteError> {
        let update =
            ViewportMetricsUpdate::with_axis(0., size.height, Axis::Vertical, false, self.physics)
                .with_fixed_item_extent(self.item_extent);
        let mut publish = |controller: &ScrollController, min, max| {
            publish(
                controller,
                update,
                ScrollBounds::new(min, max).expect("discovered interval contains a child"),
            )
        };
        let previous = self.scroll_extents();
        publish(&self.controller, previous.0, previous.1)?;
        let mut offset = self.controller.offset();
        let mut controller_revision = self.controller.revision();
        let mut window = self.window(size.height, offset);
        let bounds = self.scroll_extents();
        if previous != bounds {
            publish(&self.controller, bounds.0, bounds.1)?;
            let clamped = self.controller.offset();
            if clamped != offset {
                offset = clamped;
                controller_revision = self.controller.revision();
                window = self.window(size.height, clamped);
            }
        }
        let geometry = WheelRowGeometry {
            size,
            item_extent: self.item_extent,
            scroll_offset: offset,
            projection: self.projection,
            magnifier: None,
            off_center_opacity: 1.,
            outside_viewport: false,
        };
        let constraints = Constraints::new(0., size.width, self.item_extent, self.item_extent);
        let center = window.as_ref().map(|(index, _)| *index);
        let children = window
            .into_iter()
            .flat_map(|(_, rows)| rows)
            .map(|(index, child)| {
                let measured = constraints.constrain(measure(&child, constraints));
                geometry.child(
                    index,
                    child,
                    measured,
                    self.item_offset(index),
                    Some(index) == center,
                )
            })
            .collect();
        let (min_scroll_extent, max_scroll_extent) = self.scroll_extents();
        Ok(SignedWheelLayout {
            size,
            offset,
            controller_revision,
            selected_index: center,
            min_scroll_extent,
            max_scroll_extent,
            children,
        })
    }

    fn scroll_extents(&self) -> (f32, f32) {
        if self.empty {
            return (0., 0.);
        }
        (
            self.first
                .map_or(f32::NEG_INFINITY, |i| self.item_offset(i)),
            self.last.map_or(f32::INFINITY, |i| self.item_offset(i)),
        )
    }

    fn item_offset(&self, item: i64) -> f32 {
        item as f32 * self.item_extent
    }

    fn row(&mut self, index: i64) -> Option<T> {
        self.cache
            .entry(index)
            .or_insert_with(|| (self.builder)(index))
            .clone()
    }

    fn window(&mut self, height: f32, offset: f32) -> Option<(i64, Vec<(i64, T)>)> {
        if self.empty {
            return None;
        }
        let extent = f64::from(self.item_extent);
        let logical = f64::from(offset) / extent;
        let mut center = (logical.round() as i64).clamp(
            self.first.unwrap_or(i64::MIN),
            self.last.unwrap_or(i64::MAX),
        );
        let half_view = f64::from(height) * f64::from(self.projection.squeeze) * 0.5 / extent;
        let floor =
            |logical: f64| ((logical + 0.5 - half_view).floor() as i64).min(logical.round() as i64);
        let ceil = |logical: f64| {
            (((logical + 0.5 + half_view).ceil() as i64).saturating_sub(1))
                .max(logical.round() as i64)
        };
        if self.row(center).is_none() {
            if let Some(anchor) = self.known_valid {
                // A distant jump must not linearly probe the space between
                // an observed valid row and an out-of-range requested row.
                let start = center;
                center = self.find_boundary(center, anchor);
                if start < anchor {
                    self.first = Some(center);
                } else {
                    self.last = Some(center);
                }
            } else {
                let candidate =
                    (floor(logical)..=ceil(logical)).find(|&index| self.row(index).is_some());
                let Some(candidate) = candidate else {
                    // The contiguous delegate is required to start near
                    // its initial position. With no row in the initial
                    // window, there is no meaningful scroll interval.
                    self.empty = true;
                    return None;
                };
                center = candidate;
            }
        }
        let center_child = self.row(center)?;
        self.known_valid = Some(center);
        let draw_offset = logical.clamp(
            self.first.map_or(f64::NEG_INFINITY, |i| i as f64),
            self.last.map_or(f64::INFINITY, |i| i as f64),
        );
        let first = floor(draw_offset).max(self.first.unwrap_or(i64::MIN));
        let last = ceil(draw_offset).min(self.last.unwrap_or(i64::MAX));
        let mut rows = Vec::new();
        for index in (first..center).rev() {
            let Some(child) = self.row(index) else {
                self.first = Some(index + 1);
                break;
            };
            rows.push((index, child));
        }
        rows.reverse();
        rows.push((center, center_child));
        if center < last {
            for index in (center + 1)..=last {
                let Some(child) = self.row(index) else {
                    self.last = Some(index - 1);
                    break;
                };
                rows.push((index, child));
            }
        }
        Some((center, rows))
    }

    fn find_boundary(&mut self, mut outside: i64, mut inside: i64) -> i64 {
        while (i128::from(outside) - i128::from(inside)).abs() > 1 {
            let probe = ((i128::from(outside) + i128::from(inside)) / 2) as i64;
            if self.row(probe).is_some() {
                inside = probe;
            } else {
                outside = probe;
            }
        }
        inside
    }
}

impl From<SignedWheelViewport<crate::Widget>> for crate::Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: SignedWheelViewport<crate::Widget>) -> Self {
        ListWheelScrollView::from_signed_parts(
            value.controller,
            value.item_extent,
            value.physics,
            value.projection,
            value.builder,
            value.selection,
        )
        .into()
    }
}
