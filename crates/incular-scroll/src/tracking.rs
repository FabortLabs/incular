//! Reuses the last user offset across independently attached viewport positions.

use std::{
    cell::RefCell,
    rc::{Rc, Weak},
    time::Duration,
};

use incular_core::ChangeNotifierSubscription;

use crate::{
    ScrollAnimationCompletion, ScrollAnimationSignal, ScrollController, ScrollControllerError,
    coordinator::WeakController,
};

type PositionCallback = Rc<dyn Fn(&ScrollController)>;

struct Position {
    attachment: u64,
    handle: WeakController,
    observer: Option<ChangeNotifierSubscription>,
}

impl Position {
    fn current(&self) -> Option<ScrollController> {
        let handle = self.handle.upgrade()?;
        (handle.attachment_id() == Some(self.attachment)).then_some(handle)
    }
}

#[derive(Default)]
struct TrackingState {
    base_offset: f32,
    last_attachment: Option<u64>,
    last_offset: Option<f32>,
    positions: Vec<Position>,
}

impl TrackingState {
    fn prune(&mut self) {
        self.positions
            .retain(|position| position.current().is_some());
        if !self
            .positions
            .iter()
            .any(|position| Some(position.attachment) == self.last_attachment)
        {
            self.last_attachment = None;
        }
        if self.positions.is_empty() {
            self.last_offset = None;
        }
    }

    fn initial_offset(&self) -> f32 {
        self.last_offset.unwrap_or(self.base_offset)
    }
}

/// Shares scroll commands and the last updated offset across multiple views.
/// Each viewport receives a distinct position and keeps its own metric
/// owner. Pass `tracker.create_position()` to each scrollable's controller.
#[derive(Clone)]
pub struct TrackingScrollController {
    state: Rc<RefCell<TrackingState>>,
    keep_scroll_offset: bool,
    on_attach: Option<PositionCallback>,
    on_detach: Option<PositionCallback>,
}

impl Default for TrackingScrollController {
    fn default() -> Self {
        Self::new()
    }
}

impl TrackingScrollController {
    #[must_use]
    pub fn new() -> Self {
        Self {
            state: Rc::new(RefCell::new(TrackingState::default())),
            keep_scroll_offset: true,
            on_attach: None,
            on_detach: None,
        }
    }

    #[must_use]
    pub fn with_initial_scroll_offset(self, offset: f32) -> Self {
        if offset.is_finite() {
            self.state.borrow_mut().base_offset = offset;
        }
        self
    }

    #[must_use]
    pub fn with_keep_scroll_offset(mut self, keep: bool) -> Self {
        self.keep_scroll_offset = keep;
        self
    }

    #[must_use]
    pub fn with_on_attach(mut self, callback: impl Fn(&ScrollController) + 'static) -> Self {
        self.on_attach = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn with_on_detach(mut self, callback: impl Fn(&ScrollController) + 'static) -> Self {
        self.on_detach = Some(Rc::new(callback));
        self
    }

    /// The position for one viewport. Its initial offset is sampled at
    /// attachment time, so even a previously built page uses the latest value.
    #[must_use]
    pub fn create_position(&self) -> ScrollController {
        let attach_state = Rc::downgrade(&self.state);
        let detach_state = attach_state.clone();
        let on_attach = self.on_attach.clone();
        let on_detach = self.on_detach.clone();
        ScrollController::new()
            .with_keep_scroll_offset(self.keep_scroll_offset)
            .with_initial_scroll_offset(self.initial_scroll_offset())
            .with_on_attach(move |position| {
                let Some(attachment) = position.attachment_id() else {
                    return;
                };
                if let Some(owner) = attach_state.upgrade() {
                    let initial = {
                        let mut state = owner.borrow_mut();
                        state.prune();
                        let initial = state.initial_offset();
                        state.positions.push(Position {
                            attachment,
                            handle: WeakController::new(position),
                            observer: None,
                        });
                        initial
                    };
                    position.configure_initial_scroll_offset(initial);
                }
                if let Some(callback) = &on_attach {
                    callback(position);
                }
                install_observer(&attach_state, position, attachment);
            })
            .with_on_detach(move |position| {
                let attachment = position.attachment_id();
                if let Some(callback) = &on_detach {
                    callback(position);
                }
                if let Some(owner) = detach_state.upgrade() {
                    let mut state = owner.borrow_mut();
                    state
                        .positions
                        .retain(|entry| Some(entry.attachment) != attachment);
                    state.prune();
                }
            })
    }

    #[must_use]
    pub fn initial_scroll_offset(&self) -> f32 {
        let mut state = self.state.borrow_mut();
        state.prune();
        state.initial_offset()
    }

    #[must_use]
    pub fn most_recently_updated_position(&self) -> Option<ScrollController> {
        let mut state = self.state.borrow_mut();
        state.prune();
        let latest = state.last_attachment?;
        state
            .positions
            .iter()
            .find(|record| record.attachment == latest)?
            .current()
    }

    #[must_use]
    pub fn positions(&self) -> Vec<ScrollController> {
        let mut state = self.state.borrow_mut();
        state.prune();
        state
            .positions
            .iter()
            .filter_map(Position::current)
            .collect()
    }

    #[must_use]
    pub fn has_clients(&self) -> bool {
        let mut state = self.state.borrow_mut();
        state.prune();
        !state.positions.is_empty()
    }

    /// Reads the single attached position. A write may fan out, but a
    /// position or offset read is ambiguous while multiple views are attached.
    pub fn try_position(&self) -> Result<ScrollController, ScrollControllerError> {
        let mut state = self.state.borrow_mut();
        state.prune();
        match state.positions.as_slice() {
            [] => Err(ScrollControllerError::NoAttachedPosition),
            [position] => position
                .current()
                .ok_or(ScrollControllerError::NoAttachedPosition),
            _ => Err(ScrollControllerError::MultipleAttachedPositions),
        }
    }

    pub fn try_offset(&self) -> Result<f32, ScrollControllerError> {
        Ok(self.try_position()?.offset())
    }

    /// Jumps each attached position. Returns whether any position moved.
    pub fn jump_to(&self, offset: f32) -> bool {
        self.try_jump_to(offset).unwrap_or(false)
    }

    /// Jumps all attached positions, rejecting a group with no clients.
    pub fn try_jump_to(&self, offset: f32) -> Result<bool, ScrollControllerError> {
        self.dispatch_group(|position| position.jump_to(offset))
    }

    /// Starts the same driven scroll in each attached position.
    pub fn animate_to(
        &self,
        offset: f32,
        duration: Duration,
        curve: incular_animation::Curve,
    ) -> bool {
        self.try_animate_to(offset, duration, curve)
            .unwrap_or(false)
    }

    /// Animates all attached positions, rejecting a group with no clients.
    pub fn try_animate_to(
        &self,
        offset: f32,
        duration: Duration,
        curve: incular_animation::Curve,
    ) -> Result<bool, ScrollControllerError> {
        if duration.is_zero() {
            return self.try_jump_to(offset);
        }
        self.dispatch_driven_group(|position| position.animate_to(offset, duration, curve.clone()))
    }

    fn dispatch_driven_group(
        &self,
        mut command: impl FnMut(&ScrollController) -> bool,
    ) -> Result<bool, ScrollControllerError> {
        if !self.has_clients() {
            return Err(ScrollControllerError::NoAttachedPosition);
        }
        let mut any = false;
        // Flutter's animateTo reads the live position list by index. A
        // synchronous Start notification can attach another position. Never
        // retain the group's borrow while invoking that position's callbacks.
        for index in 0.. {
            let next = self
                .state
                .borrow()
                .positions
                .get(index)
                .map(Position::current);
            let Some(position) = next else { break };
            if let Some(position) = position {
                any |= command(&position);
            }
        }
        Ok(any)
    }

    fn command_batch(&self) -> Vec<(u64, ScrollController)> {
        let mut state = self.state.borrow_mut();
        state.prune();
        state
            .positions
            .iter()
            .filter_map(|position| Some((position.attachment, position.current()?)))
            .collect()
    }

    fn dispatch_group(
        &self,
        mut command: impl FnMut(&ScrollController) -> bool,
    ) -> Result<bool, ScrollControllerError> {
        let batch = self.command_batch();
        if batch.is_empty() {
            return Err(ScrollControllerError::NoAttachedPosition);
        }
        let mut any = false;
        for (attachment, position) in batch {
            // A listener on an earlier position can detach a later one.
            if position.attachment_id() == Some(attachment) {
                any |= command(&position);
            }
        }
        Ok(any)
    }

    /// Resolves when every position's request finishes or is interrupted.
    pub fn animate_to_completion(
        &self,
        offset: f32,
        duration: Duration,
        curve: incular_animation::Curve,
    ) -> ScrollAnimationCompletion {
        if !offset.is_finite() || duration.is_zero() {
            self.animate_to(offset, duration, curve);
            return ScrollAnimationCompletion::ready();
        }
        let (completion, signal) = ScrollAnimationCompletion::pending();
        let _ = self.dispatch_driven_group(|position| {
            position.queue_animation(
                offset,
                duration,
                curve.clone(),
                Some(ScrollAnimationSignal::fork(&signal)),
            )
        });
        completion
    }
}

fn install_observer(
    owner: &Weak<RefCell<TrackingState>>,
    position: &ScrollController,
    attachment: u64,
) {
    let Some(state) = owner.upgrade() else { return };
    if position.attachment_id() != Some(attachment) {
        return;
    }
    let source = WeakController::new(position);
    let owner = owner.clone();
    let observer = position.add_position_listener(move || {
        let (Some(owner), Some(position)) = (owner.upgrade(), source.upgrade()) else {
            return;
        };
        if position.attachment_id() != Some(attachment) {
            return;
        }
        let mut state = owner.borrow_mut();
        state.last_attachment = Some(attachment);
        state.last_offset = Some(position.offset());
    });
    if let Some(entry) = state
        .borrow_mut()
        .positions
        .iter_mut()
        .find(|entry| entry.attachment == attachment)
    {
        entry.observer = Some(observer);
    };
}
