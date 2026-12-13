use std::{cell::RefCell, rc::Rc};

use incular_core::reactivity::Subscription;
use incular_widgets::{DoubleAnimation, ProxyAnimation, TrainHoppingAnimation, always_dismissed};

/// Owns the outgoing route's secondary proxy and, only when necessary, a
/// temporary link that follows the previous animation until a new one meets
/// it. Installing a parent never disposes the proxy's outgoing train first:
/// the proxy samples that train before it switches.
#[derive(Clone)]
pub(crate) struct RouteSecondary(Rc<SecondaryState>);

struct SecondaryState {
    proxy: ProxyAnimation,
    binding: RefCell<Binding>,
}

#[derive(Default)]
struct Binding {
    target: Option<(DoubleAnimation, bool)>,
    generation: u64,
    handoff: Option<Handoff>,
}

struct Handoff {
    train: TrainHoppingAnimation,
    _status: Subscription,
}

impl RouteSecondary {
    pub(crate) fn new() -> Self {
        Self(Rc::new(SecondaryState {
            proxy: ProxyAnimation::new(Some(always_dismissed())),
            binding: RefCell::default(),
        }))
    }

    pub(crate) fn proxy(&self) -> ProxyAnimation {
        self.0.proxy.clone()
    }

    pub(crate) fn update(&self, target: Option<(DoubleAnimation, bool)>) {
        let (generation, previous) = {
            let mut binding = self.0.binding.borrow_mut();
            if binding.target == target {
                return;
            }
            binding.target = target.clone();
            binding.generation = binding.generation.wrapping_add(1);
            (binding.generation, binding.handoff.take())
        };
        let current = previous
            .as_ref()
            .map(|handoff| handoff.train.current_train())
            .or_else(|| self.0.proxy.parent());
        let parent = match (current, target) {
            (Some(current), Some((next, _)))
                if next.status().is_animating() && current.value() != next.value() =>
            {
                let train = TrainHoppingAnimation::new(current, Some(next.clone()))
                    .on_switched_train({
                        let state = Rc::downgrade(&self.0);
                        move || {
                            if let Some(state) = state.upgrade() {
                                state.finish(generation);
                            }
                        }
                    });
                // An outgoing and incoming animation may never meet, e.g.
                // when the incoming push is itself reversed while waiting.
                let status = next.observe_status({
                    let state = Rc::downgrade(&self.0);
                    move |status| {
                        if !status.is_animating()
                            && let Some(state) = state.upgrade()
                        {
                            state.finish(generation);
                        }
                    }
                });
                let parent = DoubleAnimation::from(train.clone());
                self.0.binding.borrow_mut().handoff = Some(Handoff {
                    train,
                    _status: status,
                });
                parent
            }
            (_, Some((next, _))) => next,
            (_, None) => always_dismissed(),
        };
        self.0.proxy.set_parent(Some(parent));
        if let Some(previous) = previous {
            previous.train.dispose();
        }
    }
}

impl SecondaryState {
    fn finish(&self, generation: u64) {
        let (target, handoff) = {
            let mut binding = self.binding.borrow_mut();
            if binding.generation != generation {
                return;
            }
            let Some(handoff) = binding.handoff.take() else {
                return;
            };
            let (target, _) = binding.target.as_ref().expect("a handoff has a target");
            (target.clone(), handoff)
        };
        self.proxy.set_parent(Some(target));
        handoff.train.dispose();
    }
}
