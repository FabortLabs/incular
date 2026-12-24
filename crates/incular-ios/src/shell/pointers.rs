//! Touches, pencils, mice and trackpads, after Flutter's
//! `FlutterViewController`.

use super::{view::IncularView, with_shell};
use incular_core::{
    InputEvent, NormalizedPressure, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind,
    PointerPanZoomEvent, PointerPanZoomPhase, PointerPhase, SECONDARY_POINTER_BUTTON,
    StylusMetadata, StylusOrientation,
    time::{Duration, Instant},
};
use incular_mobile::{ScrollSample, TouchSample, sample_time};
use incular_platform::PlatformEvent;
use objc2::{MainThreadOnly, rc::Retained, runtime::ProtocolObject, sel};
use objc2_foundation::{NSArray, NSPoint, NSProcessInfo, NSSet};
use objc2_ui_kit::{
    UIEvent, UIEventButtonMask, UIEventType, UIGestureRecognizer, UIGestureRecognizerState,
    UIHoverGestureRecognizer, UIPanGestureRecognizer, UIPinchGestureRecognizer,
    UIRotationGestureRecognizer, UIScrollTypeMask, UITouch, UITouchPhase, UITouchType,
};
use std::{
    cell::{Cell, OnceCell, RefCell},
    collections::HashMap,
};

/// Devices UIKit has no identity for. A touch is told by its address.
const HOVERING_MOUSE: u64 = 1;
const PANNING_TRACKPAD: u64 = 2;
const PINCHING_TRACKPAD: u64 = 3;

/// How long the fingers take to leave the trackpad after a scroll ends.
const LIFT_TIME: f64 = 0.1;

pub(super) struct Pointers {
    pan: OnceCell<Retained<UIPanGestureRecognizer>>,
    rotation: OnceCell<Retained<UIRotationGestureRecognizer>>,
    /// The mouse, in points.
    mouse: Cell<NSPoint>,
    wheel_turned: Cell<NSPoint>,
    /// The buttons each mouse press holds.
    held: RefCell<HashMap<u64, u32>>,
    /// From when an unmoved mouse means that fingers came to rest on the
    /// trackpad, which stops a coasting page.
    rest_from: Cell<f64>,
    /// Until when a new scroll stops one that coasts.
    coasts_until: Cell<f64>,
}

impl Default for Pointers {
    fn default() -> Self {
        Self {
            pan: OnceCell::new(),
            rotation: OnceCell::new(),
            mouse: Cell::new(NSPoint::ZERO),
            wheel_turned: Cell::new(NSPoint::ZERO),
            held: RefCell::default(),
            rest_from: Cell::new(f64::MAX),
            coasts_until: Cell::new(0.0),
        }
    }
}

fn uptime() -> f64 {
    NSProcessInfo::processInfo().systemUptime()
}

fn is_over(state: UIGestureRecognizerState) -> bool {
    state == UIGestureRecognizerState::Ended || state == UIGestureRecognizerState::Cancelled
}

fn address<T>(object: &T) -> u64 {
    std::ptr::from_ref(object) as usize as u64
}

impl Pointers {
    /// Watches for a mouse and a trackpad, which send no touches. The
    /// recognizers take none, so that touches still reach the view.
    pub(super) fn install(&self, view: &IncularView) {
        let mtm = view.mtm();
        // SAFETY: the actions take their recognizer, and the view outlives
        // the recognizers it owns.
        let (hover, wheel, pan, pinch, rotation) = unsafe {
            (
                UIHoverGestureRecognizer::initWithTarget_action(
                    mtm.alloc(),
                    Some(view),
                    Some(sel!(pointerHovers:)),
                ),
                UIPanGestureRecognizer::initWithTarget_action(
                    mtm.alloc(),
                    Some(view),
                    Some(sel!(wheelTurns:)),
                ),
                UIPanGestureRecognizer::initWithTarget_action(
                    mtm.alloc(),
                    Some(view),
                    Some(sel!(trackpadPans:)),
                ),
                UIPinchGestureRecognizer::initWithTarget_action(
                    mtm.alloc(),
                    Some(view),
                    Some(sel!(trackpadPinches:)),
                ),
                UIRotationGestureRecognizer::new(mtm),
            )
        };
        wheel.setAllowedScrollTypesMask(UIScrollTypeMask::Discrete);
        pan.setAllowedScrollTypesMask(UIScrollTypeMask::Continuous);
        let recognizers: [&UIGestureRecognizer; 5] = [&hover, &wheel, &pan, &pinch, &rotation];
        for recognizer in recognizers {
            if !std::ptr::addr_eq(recognizer, &*hover) {
                recognizer.setAllowedTouchTypes(&NSArray::new());
            }
            recognizer.setDelegate(Some(ProtocolObject::from_ref(view)));
            view.addGestureRecognizer(recognizer);
        }
        let _ = self.pan.set(pan);
        let _ = self.rotation.set(rotation);
    }

    pub(super) fn touches(
        &self,
        view: &IncularView,
        touches: &NSSet<UITouch>,
        event: Option<&UIEvent>,
        cancelled: bool,
    ) {
        let scale = view.contentScaleFactor();
        let (uptime, now) = (uptime(), Instant::now());
        let pressed = event.map_or(0, |event| buttons(event.buttonMask()));
        let mut samples = Vec::with_capacity(touches.len());
        for touch in touches {
            let location = touch.locationInView(Some(view));
            let phase = match touch.phase() {
                _ if cancelled => PointerPhase::Cancel,
                UITouchPhase::Began => PointerPhase::Down,
                UITouchPhase::Moved | UITouchPhase::Stationary => PointerPhase::Move,
                UITouchPhase::Ended => PointerPhase::Up,
                _ => PointerPhase::Cancel,
            };
            let kind = match touch.r#type() {
                UITouchType::Pencil => PointerDeviceKind::Stylus,
                UITouchType::IndirectPointer => PointerDeviceKind::Mouse,
                _ => PointerDeviceKind::Touch,
            };
            // A touch object keeps its identity for the whole contact.
            let pointer = address(&*touch);
            let mouse = kind == PointerDeviceKind::Mouse;
            let (buttons, button) = if mouse {
                self.mouse_buttons(pointer, phase, pressed)
            } else {
                // A contact presses the primary button.
                match phase {
                    PointerPhase::Down => (PRIMARY_POINTER_BUTTON, Some(PRIMARY_POINTER_BUTTON)),
                    PointerPhase::Up => (0, Some(PRIMARY_POINTER_BUTTON)),
                    PointerPhase::Move => (PRIMARY_POINTER_BUTTON, None),
                    _ => (0, None),
                }
            };
            let stylus = (kind == PointerDeviceKind::Stylus).then(|| StylusMetadata {
                orientation: Some(StylusOrientation {
                    altitude: touch.altitudeAngle() as f32,
                    azimuth: (touch.azimuthAngleInView(Some(view)) as f32)
                        .rem_euclid(std::f32::consts::TAU),
                }),
                barrel_button: false,
            });
            let sample = TouchSample {
                pointer,
                device: if mouse { pointer } else { 0 },
                phase,
                kind,
                x: location.x * scale,
                y: location.y * scale,
                pressure: NormalizedPressure::from_range(
                    touch.force(),
                    touch.maximumPossibleForce(),
                ),
                buttons,
                button,
                stylus,
                time: sample_time(
                    now,
                    Duration::try_from_secs_f64(uptime - touch.timestamp()).unwrap_or_default(),
                ),
                embedder_id: 0,
            };
            samples.push(sample);
            // The mouse is told by its hover again once the press is over.
            if mouse && matches!(phase, PointerPhase::Up | PointerPhase::Cancel) {
                samples.push(TouchSample {
                    phase: PointerPhase::Exit,
                    buttons: 0,
                    button: None,
                    ..sample
                });
            }
        }
        with_shell(|shell| {
            for sample in samples {
                shell.engine.touch(sample);
            }
        });
    }

    /// The buttons a mouse holds after this sample, and the one it changed.
    fn mouse_buttons(&self, pointer: u64, phase: PointerPhase, pressed: u32) -> (u32, Option<u32>) {
        let mut held = self.held.borrow_mut();
        match phase {
            PointerPhase::Down => {
                let pressed = if pressed == 0 {
                    PRIMARY_POINTER_BUTTON
                } else {
                    pressed
                };
                held.insert(pointer, pressed);
                (pressed, Some(1 << pressed.trailing_zeros()))
            }
            PointerPhase::Up => {
                let released = held.remove(&pointer).unwrap_or(PRIMARY_POINTER_BUTTON);
                (0, Some(1 << released.trailing_zeros()))
            }
            PointerPhase::Move => (
                held.get(&pointer)
                    .copied()
                    .unwrap_or(PRIMARY_POINTER_BUTTON),
                None,
            ),
            _ => {
                held.remove(&pointer);
                (0, None)
            }
        }
    }

    pub(super) fn hover(&self, view: &IncularView, recognizer: &UIHoverGestureRecognizer) {
        let location = recognizer.locationInView(Some(view));
        let rests = self.mouse.replace(location) == location;
        let scale = view.contentScaleFactor();
        let state = recognizer.state();
        let phase = if state == UIGestureRecognizerState::Began {
            PointerPhase::Enter
        } else if is_over(state) {
            PointerPhase::Exit
        } else {
            PointerPhase::Move
        };
        let sample = TouchSample {
            pointer: HOVERING_MOUSE,
            device: HOVERING_MOUSE,
            phase,
            kind: PointerDeviceKind::Mouse,
            x: location.x * scale,
            y: location.y * scale,
            pressure: None,
            buttons: 0,
            button: None,
            stylus: None,
            time: Instant::now(),
            embedder_id: 0,
        };
        let stops_page = rests
            && uptime() > self.rest_from.get()
            && !NSProcessInfo::processInfo().isiOSAppOnMac();
        with_shell(|shell| {
            shell.engine.touch(sample);
            if stops_page {
                shell.engine.cancel_scroll_inertia(sample.x, sample.y);
            }
        });
        if stops_page {
            self.rest_from.set(f64::MAX);
        }
    }

    pub(super) fn wheel(&self, view: &IncularView, recognizer: &UIPanGestureRecognizer) {
        let scale = view.contentScaleFactor();
        let location = recognizer.locationInView(Some(view));
        self.mouse.set(location);
        let turned = recognizer.translationInView(Some(view));
        let next = if recognizer.state() == UIGestureRecognizerState::Ended {
            NSPoint::ZERO
        } else {
            turned
        };
        let before = self.wheel_turned.replace(next);
        let sample = ScrollSample {
            x: location.x * scale,
            y: location.y * scale,
            delta_x: (turned.x - before.x) * scale,
            delta_y: (before.y - turned.y) * scale,
            time: Instant::now(),
        };
        with_shell(|shell| shell.engine.scroll(sample));
    }

    pub(super) fn trackpad_pan(&self, view: &IncularView, recognizer: &UIPanGestureRecognizer) {
        let state = recognizer.state();
        if is_over(state) {
            let now = uptime();
            let velocity = recognizer.velocityInView(Some(view));
            self.rest_from.set(now + LIFT_TIME);
            // How long macOS lets a page coast after this speed.
            self.coasts_until
                .set(now + 0.1821 * velocity.x.max(velocity.y).ln() - 0.4825);
        }
        let pan = recognizer.translationInView(Some(view));
        self.pan_zoom(
            view,
            recognizer,
            PANNING_TRACKPAD,
            PointerPanZoomPhase::Update {
                pan: Offset::new(pan.x as f32, pan.y as f32),
                scale: 1.0,
                rotation: 0.0,
            },
        );
    }

    pub(super) fn trackpad_pinch(&self, view: &IncularView, recognizer: &UIPinchGestureRecognizer) {
        let rotation = self
            .rotation
            .get()
            .map_or(0.0, |rotation| rotation.rotation());
        self.pan_zoom(
            view,
            recognizer,
            PINCHING_TRACKPAD,
            PointerPanZoomPhase::Update {
                pan: Offset::ZERO,
                scale: recognizer.scale() as f32,
                rotation: rotation as f32,
            },
        );
    }

    fn pan_zoom(
        &self,
        view: &IncularView,
        recognizer: &UIGestureRecognizer,
        device: u64,
        update: PointerPanZoomPhase,
    ) {
        let location = recognizer.locationInView(Some(view));
        self.mouse.set(location);
        let state = recognizer.state();
        let phase = if state == UIGestureRecognizerState::Began {
            PointerPanZoomPhase::Start
        } else if is_over(state) {
            PointerPanZoomPhase::End
        } else {
            update
        };
        let time = Instant::now();
        let event = PlatformEvent::InputAt {
            input: InputEvent::PointerPanZoom(PointerPanZoomEvent {
                device,
                pointer: device,
                position: Offset::new(location.x as f32, location.y as f32),
                phase,
                time,
                synthesized: false,
            }),
            time,
            embedder_id: 0,
        };
        with_shell(|shell| shell.engine.platform_event(event));
    }

    /// Stops a coasting page when the fingers touch the trackpad again.
    pub(super) fn watch_for_inertia(
        &self,
        view: &IncularView,
        recognizer: &UIGestureRecognizer,
        event: &UIEvent,
    ) {
        let panning = self
            .pan
            .get()
            .is_some_and(|pan| std::ptr::addr_eq(&**pan, recognizer));
        if panning && event.r#type() == UIEventType::Scroll {
            let location = recognizer.locationInView(Some(view));
            self.mouse.set(location);
            if event.timestamp() < self.coasts_until.get() {
                self.coasts_until.set(0.0);
                let scale = view.contentScaleFactor();
                with_shell(|shell| {
                    shell
                        .engine
                        .cancel_scroll_inertia(location.x * scale, location.y * scale);
                });
            }
        }
    }
}

fn buttons(mask: UIEventButtonMask) -> u32 {
    let mut buttons = 0;
    if mask.contains(UIEventButtonMask::Primary) {
        buttons |= PRIMARY_POINTER_BUTTON;
    }
    if mask.contains(UIEventButtonMask::Secondary) {
        buttons |= SECONDARY_POINTER_BUTTON;
    }
    buttons
}
