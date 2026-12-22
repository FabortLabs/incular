//! Platform and accessibility feedback for a mounted gesture.

use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};

use incular_config::TargetPlatform;
use incular_core::fast_hash::FastHashMap;
use incular_platform::{HapticFeedbackType, SemanticsEvent, SystemSound, SystemSoundType};
use incular_semantics::SemanticNodeId;

use crate::{
    BuildContext,
    tree::{ElementId, HapticFeedbackSink, SemanticEventSink},
};

#[derive(Default)]
pub(crate) struct FeedbackTargets(RefCell<FastHashMap<ElementId, Weak<FeedbackTarget>>>);

pub(crate) struct FeedbackTarget {
    mounted: Cell<bool>,
    nodes: Cell<[Option<SemanticNodeId>; 2]>,
}

impl FeedbackTargets {
    pub(crate) fn bind(
        &self,
        element: ElementId,
        resolve: impl FnOnce() -> [Option<SemanticNodeId>; 2],
    ) -> Rc<FeedbackTarget> {
        let mut scope = self.0.borrow_mut();
        if let Some(target) = scope.get(&element).and_then(Weak::upgrade) {
            return target;
        }
        let target = Rc::new(FeedbackTarget {
            mounted: Cell::new(true),
            nodes: Cell::new(resolve()),
        });
        scope.insert(element, Rc::downgrade(&target));
        target
    }

    pub(crate) fn refresh(
        &self,
        mut resolve: impl FnMut(ElementId) -> [Option<SemanticNodeId>; 2],
    ) {
        self.0.borrow_mut().retain(|&id, target| {
            let Some(target) = target.upgrade() else {
                return false;
            };
            target.nodes.set(resolve(id));
            true
        });
    }

    pub(crate) fn unmount(&self, element: ElementId) {
        if self.0.borrow().is_empty() {
            return;
        }
        if let Some(target) = self
            .0
            .borrow_mut()
            .remove(&element)
            .and_then(|target| target.upgrade())
        {
            target.mounted.set(false);
            target.nodes.set([None; 2]);
        }
    }
}

impl Drop for FeedbackTargets {
    fn drop(&mut self) {
        for target in self.0.get_mut().values().filter_map(Weak::upgrade) {
            target.mounted.set(false);
            target.nodes.set([None; 2]);
        }
    }
}

/// A window-local feedback handle for a mounted widget. It can be moved
/// into a gesture callback without holding the borrowed build context.
#[derive(Clone)]
pub struct Feedback {
    platform: TargetPlatform,
    sound: Option<SystemSound>,
    haptics: Option<HapticFeedbackSink>,
    events: Option<SemanticEventSink>,
    target: Option<Rc<FeedbackTarget>>,
}

impl Feedback {
    #[must_use]
    pub fn of(context: &BuildContext<'_>) -> Self {
        Self {
            platform: context.depend_on::<TargetPlatform>().unwrap_or_default(),
            sound: context.system_sound(),
            haptics: context.haptic_feedback(),
            events: context.find::<SemanticEventSink>(),
            target: context.feedback_target(),
        }
    }

    /// Plays the platform tap sound where supported and sends a tap event.
    pub fn for_tap(&self) {
        self.emit(false);
    }

    /// Sends the long-press event and the platform's sound or haptic effect.
    pub fn for_long_press(&self) {
        self.emit(true);
    }

    /// Adds tap feedback before calling the supplied handler. An absent
    /// handler remains absent and does not register a gesture.
    #[must_use]
    pub fn wrap_for_tap<F: Fn() + 'static>(
        &self,
        handler: Option<F>,
    ) -> Option<impl Fn() + 'static> {
        let feedback = self.clone();
        handler.map(move |handler| {
            move || {
                feedback.for_tap();
                handler();
            }
        })
    }

    /// Adds long-press feedback before calling the supplied handler.
    #[must_use]
    pub fn wrap_for_long_press<F: Fn() + 'static>(
        &self,
        handler: Option<F>,
    ) -> Option<impl Fn() + 'static> {
        let feedback = self.clone();
        handler.map(move |handler| {
            move || {
                feedback.for_long_press();
                handler();
            }
        })
    }

    fn emit(&self, long_press: bool) {
        if let Some(target) = &self.target {
            if !target.mounted.get() {
                return;
            }
            if let (Some(sink), Some(node)) =
                (&self.events, target.nodes.get()[usize::from(long_press)])
            {
                let event = if long_press {
                    SemanticsEvent::LongPress
                } else {
                    SemanticsEvent::Tap
                };
                sink.emit(Some(node), event);
            }
        }
        play_platform_feedback(
            self.platform,
            self.sound.as_ref(),
            self.haptics.as_ref(),
            long_press,
        );
    }
}

pub(crate) fn play_platform_feedback(
    platform: TargetPlatform,
    sound: Option<&SystemSound>,
    haptics: Option<&HapticFeedbackSink>,
    long_press: bool,
) {
    let click = || {
        if let Some(sound) = sound {
            sound.play(SystemSoundType::Click);
        }
    };
    let vibrate = |effect| {
        if let Some(haptics) = haptics {
            haptics.emit(effect);
        }
    };
    match (platform, long_press) {
        (TargetPlatform::Android | TargetPlatform::Fuchsia, false) => click(),
        (TargetPlatform::Android | TargetPlatform::Fuchsia, true) => {
            vibrate(HapticFeedbackType::Vibrate)
        }
        (TargetPlatform::Ios, true) => {
            click();
            vibrate(HapticFeedbackType::HeavyImpact);
        }
        _ => {}
    }
}
