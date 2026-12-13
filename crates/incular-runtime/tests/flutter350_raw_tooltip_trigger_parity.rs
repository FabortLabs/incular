//! Exact trigger intents from Flutter 3.50.0 widgets/raw_tooltip_test.dart.
use incular_config::Constraints;
use incular_core::{
    Color, InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
    PointerSampleMetadata, Size, time::Instant,
};
use incular_runtime::Runtime;
use incular_widgets::{
    Center, RawTooltip, RawTooltipController, TooltipComponentBuilder, TooltipTriggerMode, Widget,
};
use std::{cell::Cell, rc::Rc, time::Duration};

struct Fixture {
    runtime: Runtime,
    start: Instant,
    controller: RawTooltipController,
    triggers: Rc<Cell<u32>>,
}

impl Fixture {
    fn new(mode: TooltipTriggerMode, delay: Duration) -> Self {
        Self::with_hover_delays(mode, delay, Duration::ZERO, Duration::ZERO)
    }

    fn with_hover_delays(
        mode: TooltipTriggerMode,
        delay: Duration,
        enter: Duration,
        exit: Duration,
    ) -> Self {
        let controller = RawTooltipController::new();
        let triggers = Rc::new(Cell::new(0));
        let capture = triggers.clone();
        let source = Widget::box_(Size::new(100., 100.), Color::WHITE);
        let tooltip = RawTooltip::with_builder(
            source,
            TooltipComponentBuilder::new(|| Widget::box_(Size::new(40., 20.), Color::BLACK)),
        )
        .controller(controller.clone())
        .trigger_mode(mode)
        .vertical_offset(24.)
        .touch_delay(delay)
        .hover_delay(enter)
        .dismiss_delay(exit)
        .on_triggered(move || capture.set(capture.get() + 1));
        let mut fixture = Self {
            runtime: Runtime::new(Center::new(tooltip).into()).unwrap(),
            start: Instant::now(),
            controller,
            triggers,
        };
        assert!(!fixture.frame(0), "first frame hidden");
        fixture
    }

    fn frame(&mut self, at: u64) -> bool {
        self.runtime
            .run_frame_at(
                Constraints::tight(Size::new(800., 600.)),
                self.start + Duration::from_millis(at),
            )
            .unwrap();
        self.runtime.tree().transient_surfaces().len() == 1
    }

    fn pointer(&mut self, pointer: u64, kind: PointerDeviceKind, phase: PointerPhase, at: u64) {
        self.pointer_at(pointer, kind, phase, at, Offset::new(400., 300.));
    }

    fn pointer_at(
        &mut self,
        pointer: u64,
        kind: PointerDeviceKind,
        phase: PointerPhase,
        at: u64,
        position: Offset,
    ) {
        self.runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer,
                device: pointer,
                kind,
                buttons: if phase == PointerPhase::Down {
                    PRIMARY_POINTER_BUTTON
                } else {
                    0
                },
                button: Some(PRIMARY_POINTER_BUTTON),
                sample: PointerSampleMetadata::EMPTY,
                phase,
                position,
            },
            self.start + Duration::from_millis(at),
        );
    }

    fn tap(&mut self, id: u64, at: u64) -> bool {
        self.pointer(id, PointerDeviceKind::Touch, PointerPhase::Down, at);
        self.pointer(id, PointerDeviceKind::Touch, PointerPhase::Up, at + 10);
        self.frame(at + 20)
    }

    fn long_press(&mut self, id: u64, at: u64) -> (bool, bool) {
        self.pointer(id, PointerDeviceKind::Touch, PointerPhase::Down, at);
        self.frame(at);
        self.frame(at + 500);
        let activated = self.frame(at + 510);
        self.pointer(id, PointerDeviceKind::Touch, PointerPhase::Up, at + 520);
        let released = self.frame(at + 530);
        (activated, released)
    }
}

const NORMAL_DELAY: Duration = Duration::from_millis(1500);

#[test]
fn tap_mode_shows_the_overlay_after_touch_tap() {
    let mut probe = Fixture::new(TooltipTriggerMode::Tap, NORMAL_DELAY);
    assert!(probe.tap(1, 10));
    assert_eq!(probe.triggers.get(), 1);
}

#[test]
fn long_press_mode_rejects_a_tap_then_shows_by_the_release_frame() {
    let mut probe = Fixture::new(TooltipTriggerMode::LongPress, NORMAL_DELAY);
    assert!(!probe.tap(1, 10));
    let (_, visible_after_release) = probe.long_press(2, 50);
    assert!(visible_after_release);
    assert_eq!(probe.triggers.get(), 1);
}

#[test]
fn manual_mode_ignores_tap_and_long_press_but_can_show_programmatically() {
    let mut probe = Fixture::new(TooltipTriggerMode::Manual, NORMAL_DELAY);
    assert!(!probe.tap(1, 10));
    assert_eq!(probe.long_press(2, 50), (false, false));
    probe
        .controller
        .show_at(probe.start + Duration::from_millis(600));
    assert!(probe.frame(610));
}

#[test]
fn long_press_overlay_stays_visible_until_delay_measured_from_release() {
    let mut probe = Fixture::new(TooltipTriggerMode::LongPress, Duration::from_secs(1));
    let far_at = 600 + Duration::from_secs(9999 * 24 * 60 * 60).as_millis() as u64;
    probe.pointer(1, PointerDeviceKind::Touch, PointerPhase::Down, 10);
    assert!(!probe.frame(509));
    let accepted = probe.frame(510);
    let held = probe.frame(far_at);
    let held_again = probe.frame(far_at + 1);
    assert_eq!(probe.controller.pending_deadline(), None);
    probe.pointer(1, PointerDeviceKind::Touch, PointerPhase::Up, far_at + 2);
    let released = probe.frame(far_at + 2);
    probe.frame(far_at + 1002);
    let expired = probe.frame(far_at + 1502);
    assert_eq!(
        [accepted, held, held_again, released, expired],
        [true, true, true, true, false]
    );
}

#[test]
fn mouse_hold_is_not_a_touch_tooltip_trigger() {
    let mut probe = Fixture::new(TooltipTriggerMode::LongPress, NORMAL_DELAY);
    probe.pointer(1, PointerDeviceKind::Mouse, PointerPhase::Down, 10);
    probe.frame(610);
    probe.pointer(1, PointerDeviceKind::Mouse, PointerPhase::Up, 610);
    let mouse = (probe.frame(620), probe.triggers.get());
    let (_, touch) = probe.long_press(2, 650);
    assert!(touch, "same live tooltip accepts a touch hold");
    assert_eq!(mouse, (false, 0), "mouse press without hover-move");
}

#[test]
fn released_long_press_expires_on_its_own_touch_deadline() {
    let mut probe = Fixture::new(TooltipTriggerMode::LongPress, Duration::from_secs(3));
    probe.pointer(1, PointerDeviceKind::Touch, PointerPhase::Down, 10);
    assert!(probe.frame(510));
    // Release outside the anchor; the captured gesture owns this release.
    probe.pointer_at(
        1,
        PointerDeviceKind::Touch,
        PointerPhase::Up,
        520,
        Offset::new(30., 30.),
    );
    assert!(probe.frame(3519));
    assert!(!probe.frame(3520));
    assert_eq!(probe.triggers.get(), 1);
}

#[test]
fn tap_starts_its_deadline_when_released() {
    let mut probe = Fixture::new(TooltipTriggerMode::Tap, Duration::from_secs(3));
    assert!(probe.tap(1, 10));
    assert!(probe.frame(3019));
    assert!(!probe.frame(3020));
}

#[test]
fn hover_stays_visible_until_exit_and_respects_both_scheduled_delays() {
    let mut probe = Fixture::with_hover_delays(
        TooltipTriggerMode::LongPress,
        NORMAL_DELAY,
        Duration::from_millis(100),
        Duration::from_millis(60),
    );
    probe.pointer_at(
        1,
        PointerDeviceKind::Mouse,
        PointerPhase::Move,
        0,
        Offset::ZERO,
    );
    probe.pointer(1, PointerDeviceKind::Mouse, PointerPhase::Move, 10);
    assert!(!probe.frame(109));
    assert!(probe.frame(110));
    assert!(probe.frame(86_400_110));
    probe.pointer_at(
        1,
        PointerDeviceKind::Mouse,
        PointerPhase::Move,
        86_400_120,
        Offset::ZERO,
    );
    assert!(probe.frame(86_400_179));
    assert!(!probe.frame(86_400_180));
}

#[test]
fn repeated_touch_holds_can_reopen_a_tooltip_that_a_tap_dismissed() {
    let mut probe = Fixture::new(TooltipTriggerMode::LongPress, NORMAL_DELAY);
    assert_eq!(probe.long_press(1, 10), (true, true));
    probe.tap(2, 570);
    assert!(!probe.frame(670), "a tap dismissed the open tooltip");
    assert_eq!(probe.triggers.get(), 1, "tap is not a long-press trigger");

    let at = 710;
    probe.pointer(3, PointerDeviceKind::Touch, PointerPhase::Down, at);
    assert!(
        !probe.frame(at + 300),
        "300 ms is before the long-press deadline"
    );
    probe.frame(at + 500);
    assert!(probe.frame(at + 510));
    assert!(
        probe.frame(at + 1_010),
        "overlay remains while the finger is held"
    );
    probe.pointer(3, PointerDeviceKind::Touch, PointerPhase::Up, at + 1_020);
    assert!(probe.frame(at + 1_030));
    assert_eq!(probe.triggers.get(), 2);
}

#[test]
fn initial_tooltip_build_shows_only_the_anchor_even_when_the_overlay_builder_has_text() {
    use incular_widgets::{SizedBox, Text, WidgetsApp, internal::Key};

    const MESSAGE: &str = "Tooltip text";
    for with_text in [true, false] {
        let controller = RawTooltipController::new();
        let child = if with_text {
            Widget::from(Text::new(MESSAGE))
        } else {
            Widget::from(SizedBox::shrink())
        }
        .with_key(Key::from("anchor"));
        let raw = RawTooltip::with_builder(
            child,
            TooltipComponentBuilder::new(|| Text::new(MESSAGE).into()),
        )
        .semantics_tooltip(MESSAGE)
        .controller(controller.clone());
        let mut runtime = Runtime::new(WidgetsApp::new(raw).into()).unwrap();
        let time = Instant::now();
        let layout = Constraints::tight(Size::new(800., 600.));
        runtime.run_frame_at(layout, time).unwrap();
        assert!(
            runtime
                .tree()
                .element_with_key(&Key::from("anchor"))
                .is_some()
        );
        assert!(runtime.tree().transient_surfaces().is_empty());

        // Positive control: the same descriptor can paint the overlay when
        // explicitly triggered. Closed did not mean the builder was absent.
        assert!(controller.show_at(time + Duration::from_millis(20)));
        runtime
            .run_frame_at(layout, time + Duration::from_millis(40))
            .unwrap();
        assert_eq!(runtime.tree().transient_surfaces().len(), 1);
    }
}

const DAY_MS: u64 = 86_400_000;
const DEFAULT_EXIT: Duration = Duration::from_millis(100);

#[test]
fn zero_delay_hover_survives_a_day_and_hides_when_the_cursor_leaves() {
    let mut probe = Fixture::with_hover_delays(
        TooltipTriggerMode::LongPress,
        NORMAL_DELAY,
        Duration::ZERO,
        DEFAULT_EXIT,
    );
    probe.pointer_at(
        1,
        PointerDeviceKind::Mouse,
        PointerPhase::Move,
        5,
        Offset::ZERO,
    );
    assert!(!probe.frame(5));
    probe.pointer(1, PointerDeviceKind::Mouse, PointerPhase::Move, 10);
    assert!(probe.frame(10));
    assert!(probe.frame(DAY_MS + 10));
    probe.pointer_at(
        1,
        PointerDeviceKind::Mouse,
        PointerPhase::Move,
        DAY_MS + 20,
        Offset::ZERO,
    );
    assert!(!probe.frame(DAY_MS + 220));
}

#[test]
fn mouse_hover_keeps_a_tooltip_open_after_a_touch_long_press_and_release() {
    let mut probe = Fixture::with_hover_delays(
        TooltipTriggerMode::LongPress,
        NORMAL_DELAY,
        Duration::ZERO,
        DEFAULT_EXIT,
    );
    probe.pointer_at(
        1,
        PointerDeviceKind::Mouse,
        PointerPhase::Move,
        5,
        Offset::ZERO,
    );
    probe.pointer(1, PointerDeviceKind::Mouse, PointerPhase::Move, 10);
    assert!(probe.frame(10));
    assert!(probe.frame(DAY_MS));
    assert_eq!(probe.long_press(2, DAY_MS + 20), (true, true));
    assert_eq!(probe.controller.pending_deadline(), None);
    assert!(probe.frame(2 * DAY_MS));
    assert!(probe.frame(3 * DAY_MS));

    probe.pointer_at(
        1,
        PointerDeviceKind::Mouse,
        PointerPhase::Move,
        3 * DAY_MS + 20,
        Offset::ZERO,
    );
    assert!(!probe.frame(4 * DAY_MS));
}

#[test]
fn a_longer_touch_delay_does_not_change_the_hover_exit_deadline() {
    let mut probe = Fixture::with_hover_delays(
        TooltipTriggerMode::LongPress,
        Duration::from_secs(1),
        Duration::ZERO,
        DEFAULT_EXIT,
    );
    probe.pointer(1, PointerDeviceKind::Mouse, PointerPhase::Move, 10);
    assert!(probe.frame(1010));
    probe.pointer_at(
        1,
        PointerDeviceKind::Mouse,
        PointerPhase::Move,
        1020,
        Offset::ZERO,
    );
    assert!(probe.frame(1119));
    probe.frame(1120);
    assert!(
        !probe.frame(1196),
        "exit uses 100 ms, not the one-second touch delay"
    );
}

#[test]
fn a_mouse_moving_onto_the_anchor_with_a_held_button_still_hovers() {
    let mut probe = Fixture::with_hover_delays(
        TooltipTriggerMode::LongPress,
        NORMAL_DELAY,
        Duration::from_secs(1),
        DEFAULT_EXIT,
    );
    probe.pointer_at(
        1,
        PointerDeviceKind::Mouse,
        PointerPhase::Down,
        10,
        Offset::ZERO,
    );
    probe.runtime.handle_input_at(
        InputEvent::PointerWithMetadata {
            pointer: 1,
            device: 1,
            kind: PointerDeviceKind::Mouse,
            buttons: PRIMARY_POINTER_BUTTON,
            button: None,
            sample: PointerSampleMetadata::EMPTY,
            phase: PointerPhase::Move,
            position: Offset::new(400., 300.),
        },
        probe.start + Duration::from_millis(20),
    );
    assert!(!probe.frame(1019));
    assert!(probe.frame(1020));

    probe.pointer(1, PointerDeviceKind::Mouse, PointerPhase::Up, 1030);
    assert!(probe.frame(10 * DAY_MS + 1030));
    probe.pointer_at(
        1,
        PointerDeviceKind::Mouse,
        PointerPhase::Move,
        10 * DAY_MS + 1040,
        Offset::ZERO,
    );
    assert!(!probe.frame(10 * DAY_MS + 2040));
}

#[test]
fn a_still_mouse_press_is_not_a_hover_trigger_even_in_tap_mode() {
    for mode in [TooltipTriggerMode::LongPress, TooltipTriggerMode::Tap] {
        let mut probe =
            Fixture::with_hover_delays(mode, NORMAL_DELAY, Duration::from_secs(1), DEFAULT_EXIT);
        probe.pointer(1, PointerDeviceKind::Mouse, PointerPhase::Down, 10);
        let release = if mode == TooltipTriggerMode::LongPress {
            1010
        } else {
            110
        };
        assert!(!probe.frame(release));
        probe.pointer(1, PointerDeviceKind::Mouse, PointerPhase::Up, release);
        assert!(!probe.frame(release + 1010));
        assert_eq!(probe.triggers.get(), 0);
    }
}

#[test]
fn a_tap_wins_against_an_ancestor_vertical_drag_and_expires_at_touch_delay() {
    use incular_widgets::GestureDetector;

    let controller = RawTooltipController::new();
    let drags = Rc::new(Cell::new(0));
    let raw = RawTooltip::with_builder(
        Widget::box_(Size::new(100., 100.), Color::WHITE),
        TooltipComponentBuilder::new(|| Widget::box_(Size::new(40., 20.), Color::BLACK)),
    )
    .controller(controller.clone())
    .trigger_mode(TooltipTriggerMode::Tap)
    .touch_delay(Duration::from_secs(3));
    let scene = GestureDetector::new(Center::new(raw)).on_vertical_drag_start({
        let drags = drags.clone();
        move |_| drags.set(drags.get() + 1)
    });
    let mut probe = Fixture {
        runtime: Runtime::new(scene.into()).unwrap(),
        start: Instant::now(),
        controller,
        triggers: Rc::new(Cell::new(0)),
    };
    assert!(!probe.frame(0));
    probe.pointer(1, PointerDeviceKind::Touch, PointerPhase::Down, 10);
    probe.pointer(1, PointerDeviceKind::Touch, PointerPhase::Up, 20);
    assert!(probe.frame(120));
    assert!(probe.frame(3019));
    probe.frame(3020);
    assert!(!probe.frame(3120));
    assert_eq!(drags.get(), 0);
}

mod feedback {
    use super::*;
    use incular_config::TargetPlatform;
    use incular_platform::{
        FlutterPlatformMessenger, HapticFeedback, SystemSoundType,
        message_codecs::{JsonMethodCodec, MethodCall},
    };
    use std::{
        cell::RefCell,
        convert::Infallible,
        future::{Future, ready},
    };

    #[derive(Debug, PartialEq)]
    enum Effect {
        Haptic(&'static str, MethodCall<serde_json::Value>),
        Sound(SystemSoundType),
    }

    type Log = Rc<RefCell<Vec<Effect>>>;

    struct Messenger(Log);

    impl FlutterPlatformMessenger for Messenger {
        type Error = Infallible;

        fn send_platform_message(
            &mut self,
            channel: &'static str,
            payload: Option<Vec<u8>>,
        ) -> impl Future<Output = Result<Option<Vec<u8>>, Infallible>> {
            self.0.borrow_mut().push(Effect::Haptic(
                channel,
                JsonMethodCodec::decode_method_call(payload.as_deref().unwrap()).unwrap(),
            ));
            ready(Ok(None))
        }
    }

    fn haptic(arguments: serde_json::Value) -> Effect {
        Effect::Haptic(
            "flutter/platform",
            MethodCall {
                method: "HapticFeedback.vibrate".into(),
                arguments,
            },
        )
    }

    fn tooltip(
        platform: TargetPlatform,
        mode: TooltipTriggerMode,
        enable: Option<bool>,
    ) -> (Fixture, Log) {
        let controller = RawTooltipController::new();
        let raw = RawTooltip::with_builder(
            Widget::box_(Size::new(100., 100.), Color::WHITE),
            TooltipComponentBuilder::new(|| Widget::box_(Size::new(40., 20.), Color::BLACK)),
        )
        .controller(controller.clone())
        .trigger_mode(mode)
        .vertical_offset(24.);
        let raw = match enable {
            Some(enable) => raw.enable_feedback(enable),
            None => raw,
        };
        let log = Rc::new(RefCell::new(Vec::new()));
        let scene = Widget::environment_scope(platform, Center::new(raw).into());
        let mut runtime = Runtime::new(scene).unwrap();
        let haptics = RefCell::new(HapticFeedback::new(Messenger(log.clone())));
        runtime.set_haptic_feedback_handler(Some(Rc::new(move |effect| {
            pollster::block_on(haptics.borrow_mut().request(Some(effect))).unwrap();
        })));
        let sounds = log.clone();
        runtime
            .system_sound()
            .bind_host(move |effect| sounds.borrow_mut().push(Effect::Sound(effect)));
        let mut fixture = Fixture {
            runtime,
            start: Instant::now(),
            controller,
            triggers: Rc::new(Cell::new(0)),
        };
        assert!(!fixture.frame(0));
        (fixture, log)
    }

    #[test]
    fn an_android_long_press_requests_one_platform_vibration_only_when_enabled() {
        for enable in [None, Some(false)] {
            let (mut probe, effects) = tooltip(
                TargetPlatform::Android,
                TooltipTriggerMode::LongPress,
                enable,
            );
            probe.pointer(1, PointerDeviceKind::Touch, PointerPhase::Down, 10);
            probe.frame(509);
            assert!(effects.borrow().is_empty());
            assert!(probe.frame(510));
            probe.pointer(1, PointerDeviceKind::Touch, PointerPhase::Up, 530);
            probe.frame(540);
            let expected = if enable == Some(false) {
                vec![]
            } else {
                vec![haptic(serde_json::Value::Null)]
            };
            assert_eq!(*effects.borrow(), expected);
        }
    }

    #[test]
    fn feedback_dispatch_uses_the_platform_policy_and_does_not_repeat_for_an_open_hover() {
        let (mut ios, effects) = tooltip(TargetPlatform::Ios, TooltipTriggerMode::LongPress, None);
        assert!(ios.long_press(1, 10).0);
        assert_eq!(
            *effects.borrow(),
            [
                Effect::Sound(SystemSoundType::Click),
                haptic(serde_json::json!("HapticFeedbackType.heavyImpact")),
            ]
        );

        let (mut android, effects) =
            tooltip(TargetPlatform::Android, TooltipTriggerMode::Tap, None);
        android.pointer(1, PointerDeviceKind::Mouse, PointerPhase::Move, 10);
        assert!(android.frame(10));
        assert!(android.tap(2, 40));
        assert!(
            effects.borrow().is_empty(),
            "the hover already created the tooltip"
        );

        android
            .controller
            .hide_at(android.start + Duration::from_millis(60));
        assert!(!android.frame(70));
        assert!(android.tap(3, 90));
        assert_eq!(*effects.borrow(), [Effect::Sound(SystemSoundType::Click)]);

        let (mut desktop, effects) =
            tooltip(TargetPlatform::Linux, TooltipTriggerMode::LongPress, None);
        assert!(desktop.long_press(1, 10).0);
        assert!(effects.borrow().is_empty());
    }
}
