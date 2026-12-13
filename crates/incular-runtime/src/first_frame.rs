use std::{cell::Cell, rc::Rc};

/// A window's rendering gate during asynchronous startup. Retained builds
/// and layout continue while the host receives no initial scene.
#[derive(Clone)]
pub struct FirstFrameController {
    state: Rc<FirstFrameState>,
}

struct FirstFrameState {
    deferred: Cell<usize>,
    sent: Cell<bool>,
    // Native semantics may be polled independently of a frame. After a
    // deferral, do not publish the loading tree between allow and redraw.
    withheld: Cell<bool>,
    warm_up_requested: Cell<bool>,
    wake: Box<dyn Fn()>,
}

impl FirstFrameController {
    pub(crate) fn new(wake: impl Fn() + 'static) -> Self {
        Self {
            state: Rc::new(FirstFrameState {
                deferred: Cell::new(0),
                sent: Cell::new(false),
                withheld: Cell::new(false),
                warm_up_requested: Cell::new(false),
                wake: Box::new(wake),
            }),
        }
    }

    /// Defers presentation until a corresponding call to
    /// [Self::allow_first_frame]. Deferring after presentation has no
    /// effect on subsequent frames.
    pub fn defer_first_frame(&self) {
        self.state.deferred.set(
            self.state
                .deferred
                .get()
                .checked_add(1)
                .expect("first frame deferral count overflow"),
        );
        if !self.state.sent.get() {
            self.state.withheld.set(true);
        }
    }

    /// Releases one deferral. Before the first submission, resumes the
    /// warm-up pipeline even if other deferrals remain in effect.
    ///
    /// Panics if no deferral is outstanding.
    pub fn allow_first_frame(&self) {
        self.state.deferred.set(
            self.state
                .deferred
                .get()
                .checked_sub(1)
                .expect("allow_first_frame without a deferral"),
        );
        if !self.state.sent.get() && !self.state.warm_up_requested.replace(true) {
            (self.state.wake)();
        }
    }

    /// Whether a newly produced frame can be sent to the host.
    #[must_use]
    pub fn send_frames_to_engine(&self) -> bool {
        self.state.sent.get() || self.state.deferred.get() == 0
    }

    pub(crate) fn has_warm_up_request(&self) -> bool {
        self.state.warm_up_requested.get()
    }

    pub(crate) fn take_warm_up_request(&self) -> bool {
        self.state.warm_up_requested.replace(false)
    }

    pub(crate) fn prepare_submission(&self) -> bool {
        if !self.send_frames_to_engine() {
            return false;
        }
        self.state.sent.set(true);
        // A release may have happened during the frame that already
        // produced the first scene; no speculative warm-up is needed.
        self.state.warm_up_requested.set(false);
        true
    }

    pub(crate) fn can_publish_semantics(&self) -> bool {
        self.state.sent.get() || !self.state.withheld.get()
    }
}
