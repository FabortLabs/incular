//! Flutter's `AnimatedSwitcher` (`widgets/animated_switcher.dart`): a new
//! child fades in over the old one, which fades out.

use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
    time::Duration,
};

use incular_animation::{
    AnimationController, AnimationStatus, Curve, CurvedAnimation, DoubleAnimation,
};
use incular_config::Alignment;
use incular_scroll::ScrollController;

use crate::environment::{OutgoingPrimaryScrollPosition, PrimaryScrollScope};
use crate::tree::{Key, RetainedState};
use crate::{Opacity, Stack, Widget};

/// Builds a child's transition from its animation value (0 hidden, 1 shown).
pub type AnimatedSwitcherTransitionBuilder = Rc<dyn Fn(Widget, f32) -> Widget>;
/// Builds a child's transition from its animation (Flutter's `Animation<double>`
/// argument). The animation already carries the switch-in and switch-out curves.
pub type AnimatedSwitcherAnimatedTransitionBuilder = Rc<dyn Fn(Widget, DoubleAnimation) -> Widget>;

/// The transition callback in use: the scalar form or the animation form.
#[derive(Clone)]
enum TransitionBuilder {
    Scalar(AnimatedSwitcherTransitionBuilder),
    Animated(AnimatedSwitcherAnimatedTransitionBuilder),
}
/// Lays out the current child above the outgoing ones.
pub type AnimatedSwitcherLayoutBuilder = Rc<dyn Fn(Option<Widget>, Vec<Widget>) -> Widget>;

/// Flutter's `AnimatedSwitcher`: when `child` changes to a widget that
/// cannot update it (another type or key), the new child transitions in
/// over `duration` while the old ones transition out.
#[derive(Clone)]
pub struct AnimatedSwitcher {
    child: Option<Widget>,
    duration: Duration,
    reverse_duration: Option<Duration>,
    switch_in_curve: Curve,
    switch_out_curve: Curve,
    transition_builder: TransitionBuilder,
    layout_builder: AnimatedSwitcherLayoutBuilder,
}

impl AnimatedSwitcher {
    #[must_use]
    pub fn new(duration: Duration, child: Option<Widget>) -> Self {
        Self {
            child,
            duration,
            reverse_duration: None,
            switch_in_curve: Curve::Linear,
            switch_out_curve: Curve::Linear,
            transition_builder: TransitionBuilder::Scalar(Rc::new(
                Self::default_transition_builder,
            )),
            layout_builder: Rc::new(Self::default_layout_builder),
        }
    }

    /// The duration of the outgoing transition. Defaults to `duration`.
    #[must_use]
    pub fn reverse_duration(mut self, duration: Duration) -> Self {
        self.reverse_duration = Some(duration);
        self
    }

    #[must_use]
    pub fn switch_in_curve(mut self, curve: Curve) -> Self {
        self.switch_in_curve = curve;
        self
    }

    #[must_use]
    pub fn switch_out_curve(mut self, curve: Curve) -> Self {
        self.switch_out_curve = curve;
        self
    }

    #[must_use]
    pub fn transition_builder(mut self, builder: impl Fn(Widget, f32) -> Widget + 'static) -> Self {
        self.transition_builder = TransitionBuilder::Scalar(Rc::new(builder));
        self
    }

    /// Like [`Self::transition_builder`], but the builder receives the
    /// transition's animation, as Flutter's `AnimatedSwitcher` does. Use it
    /// to inspect its status or to compose it into another animation.
    #[must_use]
    pub fn animated_transition_builder(
        mut self,
        builder: impl Fn(Widget, DoubleAnimation) -> Widget + 'static,
    ) -> Self {
        self.transition_builder = TransitionBuilder::Animated(Rc::new(builder));
        self
    }

    #[must_use]
    pub fn layout_builder(
        mut self,
        builder: impl Fn(Option<Widget>, Vec<Widget>) -> Widget + 'static,
    ) -> Self {
        self.layout_builder = Rc::new(builder);
        self
    }

    /// Flutter's `defaultTransitionBuilder`: a fade.
    #[must_use]
    pub fn default_transition_builder(child: Widget, animation: f32) -> Widget {
        Opacity::new(animation, child).into()
    }

    /// Flutter's `defaultLayoutBuilder`: a centered stack, outgoing children
    /// below the current one.
    #[must_use]
    pub fn default_layout_builder(current: Option<Widget>, previous: Vec<Widget>) -> Widget {
        Stack::new(previous.into_iter().chain(current))
            .alignment(Alignment::CENTER)
            .into()
    }
}

struct Entry {
    controller: AnimationController,
    /// The controller through the switch-in and switch-out curves.
    animation: DoubleAnimation,
    child: RefCell<Widget>,
    outgoing_primary: RefCell<Option<(ScrollController, Rc<PrimaryScrollScope>)>>,
    key: u64,
}

struct SwitcherState {
    config: RefCell<Option<Rc<AnimatedSwitcher>>>,
    current: RefCell<Option<Rc<Entry>>>,
    outgoing: RefCell<Vec<Rc<Entry>>>,
    child_number: Cell<u64>,
    revision: RefCell<Rc<Cell<u64>>>,
    this: RefCell<Weak<SwitcherState>>,
}

impl RetainedState for SwitcherState {
    fn rebind_revision(&self, revision: Rc<Cell<u64>>) {
        *self.revision.borrow_mut() = revision;
    }
}

impl SwitcherState {
    fn bump(&self) {
        let revision = self.revision.borrow().clone();
        revision.set(revision.get().wrapping_add(1));
    }

    fn remove_outgoing(&self, entry: &Rc<Entry>) {
        self.outgoing
            .borrow_mut()
            .retain(|other| !Rc::ptr_eq(other, entry));
    }

    /// `initState` / `didUpdateWidget` for a new descriptor.
    fn update(self: &Rc<Self>, config: &Rc<AnimatedSwitcher>) {
        let previous = self.config.replace(Some(config.clone()));
        let Some(previous) = previous else {
            self.add_entry(config, false);
            return;
        };
        if Rc::ptr_eq(&previous, config) {
            return;
        }
        let current = self.current.borrow().clone();
        match (&config.child, current) {
            (Some(child), Some(entry)) if child.can_update(&entry.child.borrow()) => {
                *entry.child.borrow_mut() = child.clone();
            }
            (None, None) => {}
            _ => {
                self.child_number.set(self.child_number.get() + 1);
                self.add_entry(config, true);
            }
        }
    }

    /// `_addEntryForNewChild`.
    fn add_entry(self: &Rc<Self>, config: &AnimatedSwitcher, animate: bool) {
        if let Some(current) = self.current.take() {
            // Register the outgoing entry before reversing: at value zero,
            // reverse completes synchronously and removes that entry.
            self.outgoing.borrow_mut().push(current.clone());
            current.controller.reverse_on_next_tick();
        }
        let Some(child) = config.child.clone() else {
            return;
        };
        let controller = AnimationController::new(config.duration);
        controller.set_reverse_duration(config.reverse_duration);
        let animation: DoubleAnimation =
            CurvedAnimation::new(controller.clone(), config.switch_in_curve.clone())
                .reverse_curve(config.switch_out_curve.clone())
                .into();
        let entry = Rc::new(Entry {
            controller: controller.clone(),
            animation,
            child: RefCell::new(child),
            outgoing_primary: RefCell::new(None),
            key: self.child_number.get(),
        });
        let weak_state = self.this.borrow().clone();
        let weak_entry = Rc::downgrade(&entry);
        controller.add_listener(move |value| {
            let (Some(state), Some(entry)) = (weak_state.upgrade(), weak_entry.upgrade()) else {
                return;
            };
            if value == 0.0 && entry.controller.status() == AnimationStatus::Reverse {
                // The exact endpoint of an ordinary exit remains observable.
                // If that child key has already reentered, do not retain two
                // instances of the same keyed child once the old one is invisible.
                let child = entry.child.borrow();
                let is_reentry = child.key().is_some()
                    && state
                        .current
                        .borrow()
                        .as_ref()
                        .is_some_and(|current| current.child.borrow().can_update(&child));
                if is_reentry {
                    state.remove_outgoing(&entry);
                }
            }
            state.bump();
        });
        let weak_state = self.this.borrow().clone();
        let weak_entry = Rc::downgrade(&entry);
        controller.add_status_listener(move |status| {
            let (Some(state), Some(entry)) = (weak_state.upgrade(), weak_entry.upgrade()) else {
                return;
            };
            // A final tick can change status without changing the numeric
            // value. Remove on status, not on the incidental value callback.
            if status == AnimationStatus::Dismissed {
                state.remove_outgoing(&entry);
                state.bump();
            }
        });
        if animate {
            controller.forward_on_next_tick();
        } else {
            controller.set_value(1.0);
        }
        *self.current.borrow_mut() = Some(entry);
    }

    fn build(&self, primary: Option<Rc<PrimaryScrollScope>>) -> Widget {
        let config = self
            .config
            .borrow()
            .clone()
            .expect("the switcher updates before it builds");
        let revision = self.revision.borrow().clone();
        let transition = |entry: &Rc<Entry>, outgoing: bool| {
            let child = entry.child.borrow().clone();
            let child = match &config.transition_builder {
                TransitionBuilder::Scalar(builder) => builder(child, entry.animation.value()),
                TransitionBuilder::Animated(builder) => builder(child, entry.animation.clone()),
            };
            let child = if let Some(primary) =
                primary.as_ref().filter(|scope| scope.controller.is_some())
            {
                let scope = if outgoing {
                    let source = primary.position_controller().expect("a live primary");
                    let mut saved = entry.outgoing_primary.borrow_mut();
                    if saved.as_ref().is_none_or(|(old, _)| old != source) {
                        // Flutter keeps a position for every child in the
                        // cross-fade. The native primary controller can
                        // own only one viewport; preserve the outgoing
                        // pixels on a private position and give the live
                        // primary position to the incoming child.
                        let mut scope = (**primary).clone();
                        scope.outgoing = Some(Rc::new(OutgoingPrimaryScrollPosition {
                            from: source.clone(),
                            local: ScrollController::new()
                                .with_initial_scroll_offset(source.offset()),
                        }));
                        *saved = Some((source.clone(), Rc::new(scope)));
                    }
                    saved.as_ref().unwrap().1.clone()
                } else {
                    primary.clone()
                };
                Widget::shared_environment_scope(scope, child)
            } else {
                child
            };
            Widget::animation_ticker_with_revision(
                entry.controller.clone(),
                false,
                revision.clone(),
                child,
            )
            .with_key(Key::SwitcherEntry(entry.key))
        };
        let current = self.current.borrow().clone();
        let current_key = current.as_ref().map(|entry| entry.key);
        let previous = self
            .outgoing
            .borrow()
            .iter()
            .filter(|entry| Some(entry.key) != current_key)
            .map(|entry| transition(entry, true))
            .collect();
        (config.layout_builder)(
            current.as_ref().map(|entry| transition(entry, false)),
            previous,
        )
    }
}

impl From<AnimatedSwitcher> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: AnimatedSwitcher) -> Self {
        let config = Rc::new(value);
        Widget::retained_builder(
            |revision| SwitcherState {
                config: RefCell::new(None),
                current: RefCell::new(None),
                outgoing: RefCell::new(Vec::new()),
                child_number: Cell::new(0),
                revision: RefCell::new(revision),
                this: RefCell::new(Weak::new()),
            },
            move |state, context, _| {
                if state.this.borrow().upgrade().is_none() {
                    *state.this.borrow_mut() = Rc::downgrade(state);
                }
                state.update(&config);
                state.build(context.depend_on_shared::<PrimaryScrollScope>())
            },
            false,
        )
    }
}
