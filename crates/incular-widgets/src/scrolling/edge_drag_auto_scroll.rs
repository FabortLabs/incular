//! Frame-driven edge scrolling for a drag proxy in a transformed viewport.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use incular_animation::Ticker;
use incular_config::AxisDirection;
use incular_core::{Offset, Rect, Size, Transform, time::Instant};
use incular_scroll::{OwnedActivity, ScrollController};

use crate::ScrollableState;

const MAX_OVERSHOOT: f32 = 20.;

/// The last laid-out viewport and its affine mapping into the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EdgeDragViewport {
    pub size: Size,
    pub local_to_window: Transform,
}

impl EdgeDragViewport {
    #[must_use]
    pub const fn new(size: Size, local_to_window: Transform) -> Self {
        Self {
            size,
            local_to_window,
        }
    }
}

/// The submitted viewport or drag rectangle cannot be used for scrolling.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum EdgeDragScrollError {
    #[error("edge dragging requires finite, nonzero viewport geometry")]
    InvalidGeometry,
    #[error("the drag target exceeds the viewport's transformed size")]
    TargetTooLarge,
}

#[derive(Clone, Copy)]
struct ActiveTarget {
    before: f32,
    after: f32,
    attachment: u64,
}

struct Segment {
    activity: OwnedActivity,
    from: f32,
    to: f32,
    started: Option<Instant>,
}

struct EdgeScrollState {
    controller: ScrollController,
    direction: AxisDirection,
    step_time: Option<Duration>,
    target: Cell<Option<ActiveTarget>>,
    segment: RefCell<Option<Segment>>,
    run: Cell<u64>,
    on_scrolled: RefCell<Option<Rc<dyn Fn()>>>,
}

impl EdgeScrollState {
    fn accepts_input(&self, attachment: u64) -> bool {
        let controller = &self.controller;
        controller.attachment_id() == Some(attachment)
            && controller.attached_physics().should_accept_user_offset(
                controller.offset(),
                controller.min_offset(),
                controller.max_offset(),
            )
    }

    fn next_offset(&self, target: ActiveTarget) -> Option<f32> {
        if !self.accepts_input(target.attachment) {
            return None;
        }
        let controller = &self.controller;
        let pixels = controller.offset();
        let min = controller.min_offset();
        let max = controller.max_offset();
        let ActiveTarget { before, after, .. } = target;
        let (toward_min, toward_max) = match self.direction {
            AxisDirection::Right | AxisDirection::Down => (before, after),
            AxisDirection::Left | AxisDirection::Up => (after, before),
        };
        let next = if toward_min > 0. && pixels > min {
            (pixels - toward_min.min(MAX_OVERSHOOT)).max(min)
        } else if toward_max > 0. && pixels < max {
            (pixels + toward_max.min(MAX_OVERSHOOT)).min(max)
        } else {
            return None;
        };
        ((next - pixels).abs() >= 1.).then_some(next)
    }

    // Take ownership outside the RefCell borrow: scrolling and completion
    // can notify application listeners that retarget or stop this scroller.
    fn tick(&self, now: Instant) -> bool {
        let run = self.run.get();
        let Some(mut segment) = self.segment.borrow_mut().take() else {
            return false;
        };
        if self.advance_segment(&mut segment, now, run) && self.run.get() == run {
            self.segment.replace(Some(segment));
            return true;
        }
        segment.activity.finish();
        // An end listener can stop and restart the scroller.
        self.run.get() != run
    }

    fn advance_segment(&self, segment: &mut Segment, now: Instant, run: u64) -> bool {
        let Some(duration) = self.step_time else {
            return false;
        };
        let Some(target) = self.target.get() else {
            return false;
        };
        if !self.accepts_input(target.attachment) || !segment.activity.is_current() {
            return false;
        }
        let start = *segment.started.get_or_insert(now);
        let fraction =
            (now.saturating_duration_since(start).as_secs_f32() / duration.as_secs_f32()).min(1.);
        let point = if fraction == 1. {
            segment.to
        } else {
            segment.from + fraction * (segment.to - segment.from)
        };
        let delta = point - self.controller.offset();
        if delta != 0. {
            let _ = segment
                .activity
                .set_velocity((segment.to - segment.from) / duration.as_secs_f32());
            if segment.activity.drive(delta).is_none() {
                return false;
            }
        }
        if self.run.get() != run {
            return true;
        }
        if fraction == 1. {
            let callback = self.on_scrolled.borrow().clone();
            if let Some(callback) = callback {
                callback();
            }
            if self.run.get() != run {
                return true;
            }
            let Some(next) = self
                .target
                .get()
                .and_then(|target| self.next_offset(target))
            else {
                return false;
            };
            segment.from = self.controller.offset();
            segment.to = next;
            segment.started = Some(now);
        }
        segment.activity.is_current()
    }
}

/// Drives a mounted scroll position while a drag proxy extends beyond its
/// viewport. Give it the viewport's last measured geometry and the proxy
/// rectangle in that same local coordinate system. The frame scheduler
/// carries each linear step to completion while the edge is still active.
pub struct EdgeDraggingAutoScroller {
    state: Rc<EdgeScrollState>,
    ticker: Rc<Ticker>,
}

impl EdgeDraggingAutoScroller {
    /// Creates a stopped scroller. A nonpositive or non-finite scalar
    /// disables motion. Scroll speed is overhang distance times the scalar.
    #[must_use]
    pub fn new(scrollable: ScrollableState, velocity_scalar: f32) -> Self {
        let step_time = if velocity_scalar.is_finite() && velocity_scalar > 0. {
            let millis = (1000. / f64::from(velocity_scalar)).round().max(1.);
            Duration::try_from_secs_f64(millis / 1000.).ok()
        } else {
            None
        };
        let state = Rc::new(EdgeScrollState {
            controller: scrollable.controller().clone(),
            direction: scrollable.axis_direction(),
            step_time,
            target: Cell::new(None),
            segment: RefCell::new(None),
            run: Cell::new(0),
            on_scrolled: RefCell::new(None),
        });
        let weak_state = Rc::downgrade(&state);
        let ticker = Rc::new_cyclic(|weak: &std::rc::Weak<Ticker>| {
            let weak = weak.clone();
            Ticker::with_frame_time(move |now, _| {
                let active = weak_state.upgrade().is_some_and(|state| state.tick(now));
                if !active && let Some(ticker) = weak.upgrade() {
                    ticker.stop();
                }
            })
        });
        Self { state, ticker }
    }

    /// Runs a callback after a completed edge-scroll step.
    #[must_use]
    pub fn on_scroll_view_scrolled(self, callback: impl Fn() + 'static) -> Self {
        self.state.on_scrolled.replace(Some(Rc::new(callback)));
        self
    }

    #[must_use]
    pub fn scrolling(&self) -> bool {
        self.ticker.is_active()
    }

    /// Starts or retargets edge scrolling. Returns false when the target is
    /// within the viewport, the scrollable is detached, or its physics
    /// reject user motion when starting from rest. An active step finishes
    /// before picking up a valid new target. Edge order follows the local
    /// scroll axis; the transform determines the size of the overhang.
    pub fn start_auto_scroll_if_necessary(
        &self,
        viewport: EdgeDragViewport,
        drag_target: Rect,
    ) -> Result<bool, EdgeDragScrollError> {
        let local = Rect::from_origin_size(Offset::ZERO, viewport.size);
        let view = viewport.local_to_window.transform_rect_bbox(local);
        let proxy = viewport.local_to_window.transform_rect_bbox(drag_target);
        if !valid_rect(view)
            || !valid_rect(proxy)
            || !valid_rect(drag_target)
            || viewport.size.width <= 0.
            || viewport.size.height <= 0.
            || view.size.width <= 0.
            || view.size.height <= 0.
        {
            self.stop_auto_scroll();
            return Err(EdgeDragScrollError::InvalidGeometry);
        }
        if proxy.size.width > view.size.width * (1. + f32::EPSILON)
            || proxy.size.height > view.size.height * (1. + f32::EPSILON)
        {
            self.stop_auto_scroll();
            return Err(EdgeDragScrollError::TargetTooLarge);
        }
        let Some(attachment) = self.state.controller.attachment_id() else {
            self.stop_auto_scroll();
            return Ok(false);
        };
        let direction = self.state.direction;
        let axis = match direction {
            AxisDirection::Left | AxisDirection::Right => Offset::new(1., 0.),
            AxisDirection::Up | AxisDirection::Down => Offset::new(0., 1.),
        };
        let vector = viewport.local_to_window.transform_vector(axis);
        let scale = vector.x.hypot(vector.y);
        let (viewport_start, viewport_end) = axis_edges(local, direction);
        let (proxy_start, proxy_end) = axis_edges(drag_target, direction);
        let before = (viewport_start - proxy_start).max(0.) * scale;
        let after = (proxy_end - viewport_end).max(0.) * scale;
        if scale <= 0. || !before.is_finite() || !after.is_finite() {
            self.stop_auto_scroll();
            return Err(EdgeDragScrollError::InvalidGeometry);
        }
        let target = ActiveTarget {
            before,
            after,
            attachment,
        };
        let controller = &self.state.controller;
        if self.state.step_time.is_none() || !self.state.accepts_input(attachment) {
            self.stop_auto_scroll();
            return Ok(false);
        }
        if self.scrolling()
            && self
                .state
                .target
                .get()
                .is_some_and(|previous| previous.attachment != attachment)
        {
            self.stop_auto_scroll();
        }
        self.state.target.set(Some(target));
        if !self.scrolling() {
            let Some(to) = self.state.next_offset(target) else {
                self.stop_auto_scroll();
                return Ok(false);
            };
            let from = controller.offset();
            let run = self.state.run.get();
            let _ = self.ticker.start();
            let activity = controller.start_owned_driven_activity();
            if self.state.run.get() != run {
                activity.finish();
                return Ok(self.scrolling());
            }
            if !activity.is_current() {
                self.stop_auto_scroll();
                return Ok(false);
            }
            self.state.segment.replace(Some(Segment {
                activity,
                from,
                to,
                started: None,
            }));
        }
        Ok(true)
    }

    /// Cancels the driver without leaving a scheduled frame or scroll lease.
    pub fn stop_auto_scroll(&self) {
        self.state.run.set(self.state.run.get().wrapping_add(1));
        self.state.target.set(None);
        self.ticker.stop();
        let segment = self.state.segment.borrow_mut().take();
        if let Some(segment) = segment {
            segment.activity.finish();
        }
    }
}

fn axis_edges(rect: Rect, direction: AxisDirection) -> (f32, f32) {
    match direction {
        AxisDirection::Left | AxisDirection::Right => {
            (rect.origin.x, rect.origin.x + rect.size.width)
        }
        AxisDirection::Up | AxisDirection::Down => {
            (rect.origin.y, rect.origin.y + rect.size.height)
        }
    }
}

fn valid_rect(rect: Rect) -> bool {
    rect.size.width >= 0.
        && rect.size.height >= 0.
        && [
            rect.origin.x,
            rect.origin.y,
            rect.size.width,
            rect.size.height,
            rect.origin.x + rect.size.width,
            rect.origin.y + rect.size.height,
        ]
        .into_iter()
        .all(f32::is_finite)
}
