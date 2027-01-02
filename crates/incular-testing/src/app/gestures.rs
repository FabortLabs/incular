//! Timed input through the same retained pointer pipeline as a real host.
use super::{Duration, FRAME, Finder, Offset, TestApp, center, time};
use incular_core::{
    InputEvent, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, PointerSampleMetadata,
    SECONDARY_POINTER_BUTTON,
};
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

const MAX_GESTURE: Duration = Duration::from_secs(30);
// Flutter's 500 ms long-press deadline and 40–300 ms double-tap interval.
const LONG_PRESS: Duration = Duration::from_millis(501);
const DOUBLE_GAP: Duration = Duration::from_millis(80);
// Flutter's velocity tracker treats >40 ms without movement as stopped.
const STOP: Duration = Duration::from_millis(50);

#[derive(Clone, Copy)]
struct Contact {
    id: u32,
    kind: PointerDeviceKind,
    button: u32,
}
impl Contact {
    fn send(self, app: &mut TestApp, phase: PointerPhase, position: Offset) {
        app.input(InputEvent::PointerWithMetadata {
            pointer: self.id.into(),
            device: if self.kind == PointerDeviceKind::Mouse {
                1
            } else {
                2
            },
            kind: self.kind,
            buttons: if matches!(phase, PointerPhase::Down | PointerPhase::Move) {
                self.button
            } else {
                0
            },
            button: matches!(phase, PointerPhase::Down | PointerPhase::Up).then_some(self.button),
            sample: PointerSampleMetadata::default(),
            phase,
            position,
        });
    }
    fn hover(self, app: &mut TestApp, position: Offset) {
        if self.kind == PointerDeviceKind::Mouse {
            Self { button: 0, ..self }.send(app, PointerPhase::Move, position);
        }
    }
}
fn point(point: Offset) {
    assert!(
        point.x.is_finite() && point.y.is_finite(),
        "test gesture needs finite coordinates"
    );
}
fn duration(value: Duration) {
    assert!(
        value >= Duration::from_millis(1) && value <= MAX_GESTURE,
        "test gesture duration must be in [1ms, 30s]"
    );
}
fn run(app: &mut TestApp, contacts: &[(Contact, Offset)], gesture: impl FnOnce(&mut TestApp)) {
    app.inside(|app| {
        app.ready();
        let result = catch_unwind(AssertUnwindSafe(|| gesture(app)));
        if let Err(panic) = result {
            for &(contact, position) in contacts {
                let _ = catch_unwind(AssertUnwindSafe(|| {
                    contact.send(app, PointerPhase::Cancel, position)
                }));
            }
            resume_unwind(panic);
        }
    });
}
fn motion(app: &mut TestApp, duration: Duration, mut sample: impl FnMut(&mut TestApp, f32)) {
    let start = time::now();
    // Even a short fling has at least four velocity samples. Long gestures
    // use ordinary display intervals; each sample has its own timestamp.
    let interval = FRAME.min(duration / 4).max(Duration::from_millis(1));
    loop {
        let passed = time::now().saturating_duration_since(start);
        if passed >= duration {
            break;
        }
        app.elapse(interval.min(duration - passed));
        let progress = (time::now().saturating_duration_since(start).as_secs_f64()
            / duration.as_secs_f64())
        .min(1.) as f32;
        sample(app, progress);
    }
}
fn interpolate(start: Offset, delta: Offset, fraction: f32) -> Offset {
    Offset::new(start.x + delta.x * fraction, start.y + delta.y * fraction)
}

impl TestApp {
    fn primary_contact(&self) -> Contact {
        let kind = if matches!(
            self.platform,
            incular_config::TargetPlatform::Android | incular_config::TargetPlatform::Ios
        ) {
            PointerDeviceKind::Touch
        } else {
            PointerDeviceKind::Mouse
        };
        Contact {
            id: 1,
            kind,
            button: PRIMARY_POINTER_BUTTON,
        }
    }

    /// Drags from the center of a visible target by logical pixels over
    /// motion_time, then stops before releasing (no intended fling).
    #[track_caller]
    pub fn drag(
        &mut self,
        target: impl Into<Finder>,
        delta: Offset,
        motion_time: Duration,
    ) -> &mut Self {
        let position = center(self.find(target));
        self.drag_at(position, delta, motion_time)
    }

    pub fn drag_at(&mut self, position: Offset, delta: Offset, motion_time: Duration) -> &mut Self {
        self.linear_gesture(position, delta, motion_time, true)
    }

    /// Drags and releases without stopping, with speed logical pixels per
    /// second. The normal recognizer determines whether inertia is eligible.
    #[track_caller]
    pub fn fling(&mut self, target: impl Into<Finder>, delta: Offset, speed: f32) -> &mut Self {
        let position = center(self.find(target));
        self.fling_at(position, delta, speed)
    }

    pub fn fling_at(&mut self, position: Offset, delta: Offset, speed: f32) -> &mut Self {
        let length = delta.x.hypot(delta.y);
        assert!(
            length.is_finite() && length > 0. && speed.is_finite() && speed > 0.,
            "fling needs a finite nonzero displacement and positive speed"
        );
        let motion_time = Duration::try_from_secs_f64(f64::from(length) / f64::from(speed))
            .expect("fling duration is out of range");
        self.linear_gesture(position, delta, motion_time, false)
    }

    fn linear_gesture(
        &mut self,
        position: Offset,
        delta: Offset,
        motion_time: Duration,
        stop: bool,
    ) -> &mut Self {
        point(position);
        point(interpolate(position, delta, 1.));
        duration(motion_time);
        let contact = self.primary_contact();
        run(self, &[(contact, position)], |app| {
            contact.hover(app, position);
            contact.send(app, PointerPhase::Down, position);
            motion(app, motion_time, |app, t| {
                contact.send(app, PointerPhase::Move, interpolate(position, delta, t))
            });
            if stop {
                app.elapse(STOP);
            }
            contact.send(app, PointerPhase::Up, interpolate(position, delta, 1.));
        });
        self
    }

    /// Holds the primary contact over the target until the long-press deadline.
    #[track_caller]
    pub fn long_press(&mut self, target: impl Into<Finder>) -> &mut Self {
        let position = center(self.find(target));
        self.long_press_at(position)
    }

    pub fn long_press_at(&mut self, position: Offset) -> &mut Self {
        point(position);
        let contact = self.primary_contact();
        run(self, &[(contact, position)], |app| {
            contact.hover(app, position);
            contact.send(app, PointerPhase::Down, position);
            app.elapse(LONG_PRESS);
            contact.send(app, PointerPhase::Up, position);
        });
        self
    }

    /// Two taps in the normal double-tap interval, without settling between.
    #[track_caller]
    pub fn double_tap(&mut self, target: impl Into<Finder>) -> &mut Self {
        let position = center(self.find(target));
        self.double_tap_at(position)
    }

    pub fn double_tap_at(&mut self, position: Offset) -> &mut Self {
        point(position);
        let contact = self.primary_contact();
        run(self, &[(contact, position)], |app| {
            contact.hover(app, position);
            for i in 0..2 {
                if i != 0 {
                    app.elapse(DOUBLE_GAP);
                }
                contact.send(app, PointerPhase::Down, position);
                contact.send(app, PointerPhase::Up, position);
            }
        });
        self
    }

    /// A secondary mouse-button click, also for tests of mobile mouse input.
    #[track_caller]
    pub fn right_click(&mut self, target: impl Into<Finder>) -> &mut Self {
        let position = center(self.find(target));
        self.right_click_at(position)
    }

    pub fn right_click_at(&mut self, position: Offset) -> &mut Self {
        point(position);
        let contact = Contact {
            id: 1,
            kind: PointerDeviceKind::Mouse,
            button: SECONDARY_POINTER_BUTTON,
        };
        run(self, &[(contact, position)], |app| {
            contact.hover(app, position);
            contact.send(app, PointerPhase::Down, position);
            contact.send(app, PointerPhase::Up, position);
        });
        self
    }

    /// Two real touch contacts move symmetrically around the target center.
    /// Scale is the ratio of final to initial contact separation.
    #[track_caller]
    pub fn pinch(
        &mut self,
        target: impl Into<Finder>,
        scale: f32,
        motion_time: Duration,
    ) -> &mut Self {
        let bounds = self.find(target);
        let span = bounds.size.width.min(bounds.size.height) * 0.5;
        self.pinch_at(center(bounds), span, span * scale, motion_time)
    }

    /// Symmetric touch pinch with a given initial and final separation in
    /// logical pixels.
    pub fn pinch_at(
        &mut self,
        position: Offset,
        initial_span: f32,
        final_span: f32,
        motion_time: Duration,
    ) -> &mut Self {
        point(position);
        duration(motion_time);
        assert!(
            initial_span.is_finite()
                && initial_span > 0.
                && final_span.is_finite()
                && final_span > 0.,
            "pinch separations must be finite and positive"
        );
        let contacts = [
            Contact {
                id: 1,
                kind: PointerDeviceKind::Touch,
                button: PRIMARY_POINTER_BUTTON,
            },
            Contact {
                id: 2,
                kind: PointerDeviceKind::Touch,
                button: PRIMARY_POINTER_BUTTON,
            },
        ];
        let at = |span: f32| {
            [
                Offset::new(position.x - span * 0.5, position.y),
                Offset::new(position.x + span * 0.5, position.y),
            ]
        };
        for p in at(initial_span).into_iter().chain(at(final_span)) {
            point(p);
        }
        let initial = at(initial_span);
        let final_points = at(final_span);
        run(
            self,
            &[(contacts[0], initial[0]), (contacts[1], initial[1])],
            |app| {
                for (contact, p) in contacts.into_iter().zip(initial) {
                    contact.send(app, PointerPhase::Down, p);
                }
                motion(app, motion_time, |app, fraction| {
                    let span = initial_span + (final_span - initial_span) * fraction;
                    for (contact, p) in contacts.into_iter().zip(at(span)) {
                        contact.send(app, PointerPhase::Move, p);
                    }
                });
                app.elapse(STOP);
                for (contact, p) in contacts.into_iter().zip(final_points) {
                    contact.send(app, PointerPhase::Up, p);
                }
            },
        );
        self
    }
}
