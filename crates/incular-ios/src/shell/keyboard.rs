//! Moves the page with the on-screen keyboard, after Flutter's
//! `KeyboardInsetManager`.
//!
//! UIKit says only where the keyboard ends up. A hidden view animated the
//! same way tells the curve it takes there.

use super::{IncularTarget, IosShell, view, with_shell};
use crate::keyboard_inset::{Frame, KeyboardChange, KeyboardNotice, Spring};
use block2::RcBlock;
use objc2::{MainThreadOnly, rc::Retained, runtime::Bool, sel};
use objc2_foundation::{
    NSNotification, NSNotificationCenter, NSNumber, NSPoint, NSRect, NSSize, NSString, NSValue,
};
use objc2_quartz_core::{CACurrentMediaTime, CADisplayLink, CASpringAnimation};
use objc2_ui_kit::{
    NSValueUIGeometryExtensions, UIKeyboardAnimationDurationUserInfoKey,
    UIKeyboardFrameBeginUserInfoKey, UIKeyboardFrameEndUserInfoKey, UIKeyboardIsLocalUserInfoKey,
    UIKeyboardWillChangeFrameNotification, UIKeyboardWillHideNotification,
    UIKeyboardWillShowNotification, UITraitEnvironment, UIUserInterfaceIdiom,
    UIUserInterfaceSizeClass, UIView,
};
use std::cell::{Cell, RefCell};

/// The page following the keyboard.
struct Motion {
    probe: Retained<UIView>,
    from: f64,
    started: f64,
    /// Without one the probe's place on screen is read every frame.
    spring: Option<Spring>,
}

thread_local! {
    static TARGET: Cell<f64> = const { Cell::new(0.0) };
    static SHOWING: Cell<bool> = const { Cell::new(false) };
    static MOTION: RefCell<Option<Motion>> = const { RefCell::new(None) };
    /// Tells the completion of a replaced motion from the current one's.
    static GENERATION: Cell<u64> = const { Cell::new(0) };
}

pub(super) fn observe(target: &IncularTarget) {
    let center = NSNotificationCenter::defaultCenter();
    // SAFETY: the target is never released and `keyboardChanged:` takes the
    // notification; the names are constants UIKit defines.
    unsafe {
        for name in [
            UIKeyboardWillShowNotification,
            UIKeyboardWillChangeFrameNotification,
            UIKeyboardWillHideNotification,
        ] {
            center.addObserver_selector_name_object(
                target,
                sel!(keyboardChanged:),
                Some(name),
                None,
            );
        }
    }
}

/// Whether frames are needed to follow the keyboard.
pub(super) fn is_moving() -> bool {
    MOTION.with_borrow(Option::is_some)
}

pub(super) fn changed(notification: &NSNotification) {
    let Some(view) = view() else { return };
    super::platform_views::focus_may_have_moved();
    let Some(screen) = view.screen_bounds() else {
        return;
    };
    let name = notification.name();
    // SAFETY: constants UIKit defines.
    let (hide, show) = unsafe {
        (
            UIKeyboardWillHideNotification,
            UIKeyboardWillShowNotification,
        )
    };
    let notice = if &*name == hide {
        KeyboardNotice::WillHide
    } else if &*name == show {
        KeyboardNotice::WillShow
    } else {
        KeyboardNotice::WillChangeFrame
    };
    // SAFETY: as above.
    let (begin, end, duration, local) = unsafe {
        (
            rect_of(notification, UIKeyboardFrameBeginUserInfoKey),
            rect_of(notification, UIKeyboardFrameEndUserInfoKey),
            number_of(notification, UIKeyboardAnimationDurationUserInfoKey)
                .map_or(0.0, |duration| duration.doubleValue()),
            number_of(notification, UIKeyboardIsLocalUserInfoKey)
                .is_none_or(|local| local.boolValue()),
        )
    };
    let traits = view.traitCollection();
    // SAFETY: plain property reads.
    let floating_window = unsafe {
        traits.userInterfaceIdiom() == UIUserInterfaceIdiom::Pad
            && traits.horizontalSizeClass() == UIUserInterfaceSizeClass::Compact
            && traits.verticalSizeClass() == UIUserInterfaceSizeClass::Regular
    };
    let change = KeyboardChange {
        notice,
        keyboard: end,
        view: frame(view.frame_on_screen()),
        screen: frame(screen),
        local,
        floating_window,
    };
    let Some(inset) = change.inset() else { return };
    // The password manager's prompt hides the keyboard at once, right after
    // it showed.
    if inset == 0.0 && duration == 0.0 {
        TARGET.set(0.0);
        stop();
        set_inset(0.0);
        return;
    }
    if TARGET.replace(inset) == inset {
        return;
    }
    let showing = begin.y > end.y;
    // A change on the way in the same direction only moves the destination.
    if SHOWING.replace(showing) != showing || !is_moving() {
        start(&view, duration);
    }
}

fn info(notification: &NSNotification, key: &NSString) -> Option<Retained<NSValue>> {
    notification
        .userInfo()?
        .objectForKey(key)?
        .downcast::<NSValue>()
        .ok()
}

fn rect_of(notification: &NSNotification, key: &NSString) -> Frame {
    info(notification, key).map_or(Frame::default(), |value| {
        // SAFETY: UIKit stores a rectangle under the frame keys.
        frame(unsafe { value.CGRectValue() })
    })
}

fn number_of(notification: &NSNotification, key: &NSString) -> Option<Retained<NSNumber>> {
    info(notification, key)?.downcast::<NSNumber>().ok()
}

const fn frame(rect: NSRect) -> Frame {
    Frame::new(
        rect.origin.x,
        rect.origin.y,
        rect.size.width,
        rect.size.height,
    )
}

const fn probe_frame(inset: f64) -> NSRect {
    NSRect::new(NSPoint::new(0.0, inset), NSSize::new(0.0, 0.0))
}

fn start(host: &UIView, duration: f64) {
    let mtm = host.mtm();
    stop();
    let from = with_shell(|shell| f64::from(shell.environment.view_insets.bottom)).unwrap_or(0.0);
    let probe = UIView::new(mtm);
    probe.setHidden(true);
    probe.setFrame(probe_frame(from));
    host.addSubview(&probe);
    let generation = GENERATION.get();
    MOTION.set(Some(Motion {
        probe: probe.clone(),
        from,
        started: CACurrentMediaTime(),
        spring: None,
    }));
    let move_probe = RcBlock::new(move || {
        probe.setFrame(probe_frame(TARGET.get()));
        probe.layoutIfNeeded();
        let spring = spring_of(&probe);
        MOTION.with_borrow_mut(|motion| {
            if let Some(motion) = motion {
                motion.spring = spring;
            }
        });
    });
    let finish = RcBlock::new(move |_finished: Bool| {
        if GENERATION.get() == generation {
            stop();
            set_inset(TARGET.get());
        }
    });
    UIView::animateWithDuration_animations_completion(duration, &move_probe, Some(&finish), mtm);
    super::update_display_link();
}

/// The spring UIKit moves the keyboard with, if it is one.
fn spring_of(probe: &UIView) -> Option<Spring> {
    // SAFETY: a plain lookup; the animation is only read.
    let animation = unsafe {
        probe
            .layer()
            .animationForKey(&NSString::from_str("position"))
    }?;
    let spring = animation.downcast::<CASpringAnimation>().ok()?;
    Some(Spring {
        stiffness: spring.stiffness(),
        damping: spring.damping(),
        mass: spring.mass(),
        initial_velocity: spring.initialVelocity(),
    })
}

fn stop() {
    GENERATION.set(GENERATION.get() + 1);
    if let Some(motion) = MOTION.take() {
        motion.probe.layer().removeAllAnimations();
        motion.probe.removeFromSuperview();
    }
}

fn set_inset(inset: f64) {
    with_shell(|shell| {
        shell.update_environment(|environment| environment.view_insets.bottom = inset as f32);
    });
}

/// Places the page where the keyboard is when this frame reaches the screen,
/// which is one frame after the display link's target.
pub(super) fn step(shell: &mut IosShell, link: &CADisplayLink) {
    let shown_at = 2.0 * link.targetTimestamp() - link.timestamp();
    let inset = MOTION.with_borrow(|motion| {
        let motion = motion.as_ref()?;
        match motion.spring {
            Some(spring) => Some(spring.value(
                motion.from,
                TARGET.get(),
                (shown_at - motion.started).max(0.0),
            )),
            // SAFETY: the copy of the layer on screen is only read.
            None => unsafe { motion.probe.layer().presentationLayer() }
                .map(|layer| layer.frame().origin.y),
        }
    });
    if let Some(inset) = inset {
        shell.update_environment(|environment| {
            environment.view_insets.bottom = inset.max(0.0) as f32;
        });
    }
}
