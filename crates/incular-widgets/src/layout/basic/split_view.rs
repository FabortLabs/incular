//! Dual-pane split-view layout primitives.

use std::{
    any::Any,
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::{Alignment, Axis, Constraints};
use incular_core::{Color, DragStartBehavior};
use typed_builder::TypedBuilder;

use super::SizedBox;
use crate::Widget;

/// Explicit positioning strategy for dual-pane splits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SplitPosition {
    /// Fixed extent for the first (left/top) pane from start.
    FromStart(f32),
    /// Fixed extent for the second (right/bottom) pane from end.
    FromEnd(f32),
    /// Proportional fraction (0.0 .. 1.0) between panes.
    Fraction(f32),
}

type DragGuardFactory = Rc<dyn Fn() -> Box<dyn Any>>;

/// A resizable dual-pane container separated by an interactive divider.
#[derive(Clone, TypedBuilder)]
pub struct SplitView {
    axis: Axis,
    #[builder(setter(into))]
    first: Widget,
    #[builder(setter(into))]
    second: Widget,
    #[builder(default = SplitPosition::Fraction(0.5))]
    pub(super) position: SplitPosition,
    #[builder(default)]
    min_first: f32,
    #[builder(default = f32::INFINITY)]
    max_first: f32,
    #[builder(default)]
    min_second: f32,
    #[builder(default = f32::INFINITY)]
    max_second: f32,
    #[builder(default = 8.0)]
    pub(super) divider_hit_extent: f32,
    #[builder(default = 1.0)]
    pub(super) divider_visual_extent: f32,
    #[builder(default, setter(strip_option))]
    divider_color: Option<Color>,
    #[builder(default, setter(skip))]
    pub(super) on_split_changed: Option<Rc<dyn Fn(f32)>>,
    #[builder(default)]
    drag_start_behavior: DragStartBehavior,
    #[builder(default, setter(skip))]
    drag_guard: Option<DragGuardFactory>,
}

impl SplitView {
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn horizontal(first: impl Into<Widget>, second: impl Into<Widget>) -> Self {
        Self {
            axis: Axis::Horizontal,
            first: first.into(),
            second: second.into(),
            position: SplitPosition::Fraction(0.5),
            min_first: 0.0,
            max_first: f32::INFINITY,
            min_second: 0.0,
            max_second: f32::INFINITY,
            divider_hit_extent: 8.0,
            divider_visual_extent: 1.0,
            divider_color: None,
            on_split_changed: None,
            drag_start_behavior: DragStartBehavior::Start,
            drag_guard: None,
        }
    }

    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn vertical(first: impl Into<Widget>, second: impl Into<Widget>) -> Self {
        Self {
            axis: Axis::Vertical,
            first: first.into(),
            second: second.into(),
            position: SplitPosition::Fraction(0.5),
            min_first: 0.0,
            max_first: f32::INFINITY,
            min_second: 0.0,
            max_second: f32::INFINITY,
            divider_hit_extent: 8.0,
            divider_visual_extent: 1.0,
            divider_color: None,
            on_split_changed: None,
            drag_start_behavior: DragStartBehavior::Start,
            drag_guard: None,
        }
    }

    /// Sets explicit fixed extent for the first pane.
    #[must_use]
    pub fn first_extent(mut self, extent: f32) -> Self {
        self.position = SplitPosition::FromStart(extent.max(0.0));
        self
    }

    /// Sets explicit fixed extent for the second pane.
    #[must_use]
    pub fn second_extent(mut self, extent: f32) -> Self {
        self.position = SplitPosition::FromEnd(extent.max(0.0));
        self
    }

    /// Sets explicit split positioning strategy.
    #[must_use]
    pub fn split_position(mut self, position: SplitPosition) -> Self {
        self.position = position;
        self
    }

    /// Convenience alias for `first_extent`.
    #[must_use]
    pub fn split_offset(self, offset: f32) -> Self {
        self.first_extent(offset)
    }

    /// Sets proportional split fraction between 0.0 and 1.0.
    #[must_use]
    pub fn split_fraction(self, fraction: f32) -> Self {
        self.split_position(SplitPosition::Fraction(fraction.clamp(0.0, 1.0)))
    }

    #[must_use]
    pub fn min_first(mut self, min: f32) -> Self {
        self.min_first = min.max(0.0);
        self
    }

    #[must_use]
    pub fn max_first(mut self, max: f32) -> Self {
        self.max_first = max.max(0.0);
        self
    }

    #[must_use]
    pub fn min_second(mut self, min: f32) -> Self {
        self.min_second = min.max(0.0);
        self
    }

    #[must_use]
    pub fn max_second(mut self, max: f32) -> Self {
        self.max_second = max.max(0.0);
        self
    }

    #[must_use]
    pub fn divider_thickness(mut self, thickness: f32) -> Self {
        self.divider_hit_extent = thickness.max(1.0);
        self.divider_visual_extent = thickness.max(0.0);
        self
    }

    #[must_use]
    pub fn divider_hit_extent(mut self, extent: f32) -> Self {
        self.divider_hit_extent = extent.max(1.0);
        self
    }

    #[must_use]
    pub fn divider_visual_extent(mut self, extent: f32) -> Self {
        self.divider_visual_extent = extent.max(0.0);
        self
    }

    #[must_use]
    pub fn divider_color(mut self, color: Color) -> Self {
        self.divider_color = Some(color);
        self
    }

    /// Called for every divider drag update with the main-axis movement since
    /// the previous update (Flutter `DragUpdateDetails.primaryDelta`). By
    /// default, the first update starts where the gesture was accepted. Use
    /// `drag_start_behavior` to include the initial movement.
    #[must_use]
    pub fn on_split_changed(mut self, callback: impl Fn(f32) + 'static) -> Self {
        self.on_split_changed = Some(Rc::new(callback));
        self
    }

    /// Selects whether drag deltas include movement used to win the gesture.
    #[must_use]
    pub fn drag_start_behavior(mut self, behavior: DragStartBehavior) -> Self {
        self.drag_start_behavior = behavior;
        self
    }

    /// Owns a resource for each accepted divider drag. The resource is
    /// released on pointer up, cancel, or when the divider unmounts.
    #[must_use]
    pub fn divider_drag_guard<G: 'static>(mut self, acquire: impl Fn() -> G + 'static) -> Self {
        self.drag_guard = Some(Rc::new(move || Box::new(acquire())));
        self
    }
}

#[derive(Default)]
struct DividerDrag(RefCell<Option<Box<dyn Any>>>);

impl crate::tree::RetainedState for DividerDrag {
    const DISPOSE_ON_UNMOUNT: bool = true;

    fn dispose(&self) {
        let guard = self.0.take();
        drop(guard);
    }

    fn rebind_revision(&self, _: Rc<Cell<u64>>) {}
}

impl From<SplitView> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(mut view: SplitView) -> Self {
        let Some(acquire) = view.drag_guard.take() else {
            return view.build(None);
        };
        Widget::mount_scoped_builder(
            |_| DividerDrag::default(),
            move |state, _| view.clone().build(Some((state.clone(), acquire.clone()))),
        )
    }
}

impl SplitView {
    fn build(self, drag: Option<(Rc<DividerDrag>, DragGuardFactory)>) -> Widget {
        let view = self;
        let callback = view.on_split_changed.clone();
        let axis = view.axis;
        let hit_thickness = view.divider_hit_extent.max(1.0);
        let visual_thickness = view.divider_visual_extent.min(hit_thickness).max(0.0);

        // The divider fills the cross axis through its centered
        // alignment: enforcement clamps the open maximum to the incoming
        // extent and the inner Align expands into it, shrinking to the
        // child when unbounded. Explicit sizes stay finite, so the fill
        // is expressed as additional constraints.
        let visual_constraints = if axis == Axis::Horizontal {
            Constraints::new(visual_thickness, visual_thickness, 0.0, f32::INFINITY)
        } else {
            Constraints::new(0.0, f32::INFINITY, visual_thickness, visual_thickness)
        };
        let hit_constraints = if axis == Axis::Horizontal {
            Constraints::new(hit_thickness, hit_thickness, 0.0, f32::INFINITY)
        } else {
            Constraints::new(0.0, f32::INFINITY, hit_thickness, hit_thickness)
        };
        let divider_visual: Widget =
            if let Some(color) = view.divider_color.filter(|_| visual_thickness > 0.0) {
                crate::Container::new()
                    .constraints(visual_constraints)
                    .alignment(Alignment::CENTER)
                    .color(color)
                    .into()
            } else {
                SizedBox::new().into()
            };

        let mut divider = crate::GestureDetector::new(
            crate::Container::new()
                .constraints(hit_constraints)
                .alignment(Alignment::CENTER)
                .child(divider_visual),
        )
        // The divider strip paints at most a thin visual line; the whole hit
        // extent must still take the drag, as Flutter split dividers do.
        .behavior(crate::gestures::HitTestBehavior::Opaque)
        .drag_start_behavior(view.drag_start_behavior)
        .on_pan_update(move |details: crate::gestures::DragUpdateDetails| {
            if let Some(ref cb) = callback {
                cb(if axis == Axis::Horizontal {
                    details.delta.x
                } else {
                    details.delta.y
                });
            }
        });

        if let Some((state, acquire)) = drag {
            let start = state.clone();
            let end = state.clone();
            let cancel = state;
            divider = divider
                .on_pan_start(move |_| {
                    if start.0.borrow().is_none() {
                        *start.0.borrow_mut() = Some(acquire());
                    }
                })
                .on_pan_end(move |_| drop(end.0.take()))
                .on_pan_cancel(move || drop(cancel.0.take()));
        }

        match view.position {
            SplitPosition::FromStart(extent) => {
                let clamped = extent.max(view.min_first).min(view.max_first);
                match axis {
                    Axis::Horizontal => {
                        let first = SizedBox::new().width(clamped).child(view.first);
                        let items: Vec<Widget> = vec![
                            first.into(),
                            divider.into(),
                            crate::Expanded::new(view.second).into(),
                        ];
                        crate::Row::new(items).into()
                    }
                    Axis::Vertical => {
                        let first = SizedBox::new().height(clamped).child(view.first);
                        let items: Vec<Widget> = vec![
                            first.into(),
                            divider.into(),
                            crate::Expanded::new(view.second).into(),
                        ];
                        crate::Column::new(items).into()
                    }
                }
            }
            SplitPosition::FromEnd(extent) => {
                let clamped = extent.max(view.min_second).min(view.max_second);
                match axis {
                    Axis::Horizontal => {
                        let second = SizedBox::new().width(clamped).child(view.second);
                        let items: Vec<Widget> = vec![
                            crate::Expanded::new(view.first).into(),
                            divider.into(),
                            second.into(),
                        ];
                        crate::Row::new(items).into()
                    }
                    Axis::Vertical => {
                        let second = SizedBox::new().height(clamped).child(view.second);
                        let items: Vec<Widget> = vec![
                            crate::Expanded::new(view.first).into(),
                            divider.into(),
                            second.into(),
                        ];
                        crate::Column::new(items).into()
                    }
                }
            }
            SplitPosition::Fraction(frac) => {
                let f1 = ((frac * 1000.0) as u32).max(1);
                let f2 = (((1.0 - frac) * 1000.0) as u32).max(1);
                match axis {
                    Axis::Horizontal => {
                        let items: Vec<Widget> = vec![
                            crate::Flexible::new(view.first).flex(f1).into(),
                            divider.into(),
                            crate::Flexible::new(view.second).flex(f2).into(),
                        ];
                        crate::Row::new(items).into()
                    }
                    Axis::Vertical => {
                        let items: Vec<Widget> = vec![
                            crate::Flexible::new(view.first).flex(f1).into(),
                            divider.into(),
                            crate::Flexible::new(view.second).flex(f2).into(),
                        ];
                        crate::Column::new(items).into()
                    }
                }
            }
        }
    }
}
