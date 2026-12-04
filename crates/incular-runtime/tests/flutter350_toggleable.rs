use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::Constraints;
use incular_core::{Color, InputEvent, Offset, PointerPhase, Rect, Size, time::Instant};
use incular_rendering::{DisplayList, PaintCommand};
use incular_runtime::{Runtime, Signal};
use incular_widgets::{
    Builder, Center, CustomPainter, Toggleable, ToggleablePainter, ToggleableState, Widget,
};

const VIEW: Size = Size {
    width: 120.,
    height: 100.,
};
const CONTROL: Size = Size {
    width: 40.,
    height: 30.,
};
const INK: Color = Color::rgba(83, 144, 193, 255);

fn frame(pump: &mut Runtime, now: Instant) -> DisplayList {
    pump.run_frame_at(Constraints::tight(VIEW), now).unwrap().0
}

#[derive(PartialEq)]
struct TestPainter(ToggleableState);

impl CustomPainter for TestPainter {
    fn paint(&self, size: Size) -> DisplayList {
        let mut list = DisplayList::new();
        list.push(PaintCommand::Rect {
            rect: Rect::from_origin_size(Offset::ZERO, size),
            color: INK,
        });
        list
    }

    fn should_repaint(&self, previous: &Self) -> bool {
        self != previous
    }
}

impl ToggleablePainter for TestPainter {}

/// toggleable_test.dart:8.
#[test]
fn neutral_toggleable_hosts_a_real_custom_painter_without_other_paint() {
    let mut runtime =
        Runtime::new(Center::new(Toggleable::painted(Some(false), CONTROL, TestPainter)).into())
            .unwrap();
    let list = frame(&mut runtime, Instant::now());
    let fills = list
        .expanded()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::Rect { rect, color } => Some((*rect, *color)),
            PaintCommand::Border { .. } => panic!("the neutral toggle must not impose a border"),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        fills,
        [(Rect::from_origin_size(Offset::ZERO, CONTROL), INK)]
    );
}

/// toggleable_test.dart:14.
#[test]
fn controlled_tristate_taps_rotate_true_mixed_false_then_true() {
    let value = Signal::new(Some(true));
    let history = Rc::new(RefCell::new(Vec::new()));
    let mut runtime = Runtime::new(
        Builder::new({
            let value = value.clone();
            let history = history.clone();
            move |_| {
                let update = value.clone();
                let history = history.clone();
                Center::new(
                    Toggleable::with_child(value.get(), Widget::box_(CONTROL, INK))
                        .tristate(true)
                        .on_changed(move |next| {
                            history.borrow_mut().push(next);
                            update.set(next);
                        }),
                )
                .into()
            }
        })
        .into(),
    )
    .unwrap();
    let mut now = Instant::now();
    let _ = frame(&mut runtime, now);
    assert!(history.borrow().is_empty());
    for (i, expected) in [None, Some(false), Some(true)].into_iter().enumerate() {
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            now += Duration::from_millis(16);
            let _ = runtime.handle_input_at(
                InputEvent::Pointer {
                    position: Offset::new(VIEW.width / 2., VIEW.height / 2.),
                    phase,
                },
                now,
            );
        }
        now += Duration::from_millis(16);
        let _ = frame(&mut runtime, now);
        assert_eq!(value.get(), expected);
        assert_eq!(history.borrow().len(), i + 1);
    }
}

#[test]
fn reaction_duration_is_sampled_at_first_mount_and_retained_by_the_key() {
    let latest = Rc::new(RefCell::new(None));
    let scene = |key: &'static str, duration: Option<u64>| -> Widget {
        let observed = latest.clone();
        let mut toggle = Toggleable::new(Some(true), move |state| {
            observed.replace(Some(state));
            Widget::box_(CONTROL, INK)
        });
        if let Some(duration) = duration {
            toggle = toggle.reaction_animation_duration(Duration::from_millis(duration));
        }
        Center::new(Widget::from(toggle).with_key(key)).into()
    };
    let read = || latest.borrow().expect("mounted visual").reaction_duration;
    let now = Instant::now();
    let mut runtime = Runtime::new(scene("default", None)).unwrap();
    let _ = frame(&mut runtime, now);
    assert_eq!(read(), Duration::from_millis(100));

    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root, scene("custom", Some(250)))
        .unwrap();
    let _ = frame(&mut runtime, now + Duration::from_millis(16));
    assert_eq!(read(), Duration::from_millis(250));
    let custom = runtime.tree().element_with_key(&"custom".into()).unwrap();
    runtime
        .schedule_update(root, scene("custom", Some(400)))
        .unwrap();
    let _ = frame(&mut runtime, now + Duration::from_millis(32));
    assert_eq!(
        runtime.tree().element_with_key(&"custom".into()),
        Some(custom)
    );
    assert_eq!(read(), Duration::from_millis(250));
}
#[derive(PartialEq)]
struct ReactionPainter(ToggleableState);

impl CustomPainter for ReactionPainter {
    fn paint(&self, size: Size) -> DisplayList {
        use incular_rendering::Canvas;
        use incular_widgets::ToggleableRadialReaction;

        let mut canvas = Canvas::default();
        canvas.rect(Rect::from_origin_size(Offset::ZERO, size), INK);
        Self::paint_radial_reaction(
            &mut canvas,
            Offset::new(size.width / 2., size.height / 2.),
            self.0,
            ToggleableRadialReaction {
                radius: 10.,
                inactive: Color::BLACK,
                active: Color::WHITE,
                hover: Color::BLACK,
                focus: Color::BLACK,
            },
        );
        canvas.finish()
    }

    fn should_repaint(&self, previous: &Self) -> bool {
        self != previous
    }
}

impl ToggleablePainter for ReactionPainter {}

#[test]
fn held_touch_drives_the_overridden_radial_reaction_and_release_clears_it() {
    let observations = Rc::new(RefCell::new(None));
    let toggle = Toggleable::painted(Some(true), CONTROL, {
        let observations = observations.clone();
        move |state| {
            observations.replace(Some(state));
            ReactionPainter(state)
        }
    })
    .reaction_animation_duration(Duration::from_millis(250))
    .on_changed(|_| {});
    let mut runtime = Runtime::new(Center::new(toggle).into()).unwrap();
    let start = Instant::now();
    let radii = |list: &DisplayList| {
        list.expanded()
            .commands()
            .iter()
            .filter_map(|command| match command {
                PaintCommand::RRect { rrect, .. } => Some(rrect.rect.size.width / 2.),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let at = |millis| start + Duration::from_millis(millis);
    assert!(radii(&frame(&mut runtime, at(0))).is_empty());

    let point = Offset::new(VIEW.width / 2., VIEW.height / 2.);
    let touch = |phase| InputEvent::PointerWithMetadata {
        pointer: 1,
        device: 1,
        kind: incular_core::PointerDeviceKind::Touch,
        buttons: if phase == PointerPhase::Down {
            incular_core::PRIMARY_POINTER_BUTTON
        } else {
            0
        },
        button: Some(incular_core::PRIMARY_POINTER_BUTTON),
        sample: incular_core::PointerSampleMetadata::EMPTY,
        position: point,
        phase,
    };
    let _ = runtime.handle_input_at(touch(PointerPhase::Down), at(1));
    for t in [110, 126] {
        let _ = frame(&mut runtime, at(t));
    }
    let middle = radii(&frame(&mut runtime, at(226)));
    assert_eq!(middle.len(), 1, "visual state: {:?}", observations.borrow());
    assert!(middle[0] > 0. && middle[0] < 10., "{middle:?}");
    assert_eq!(
        observations.borrow().expect("visual state").down_position,
        Some(Offset::new(CONTROL.width / 2., CONTROL.height / 2.))
    );
    assert_eq!(radii(&frame(&mut runtime, at(396))), [10.]);

    let _ = runtime.handle_input_at(touch(PointerPhase::Up), at(400));
    let _ = frame(&mut runtime, at(410));
    assert_eq!(
        observations.borrow().expect("visual state").down_position,
        None
    );
    assert!(radii(&frame(&mut runtime, at(680))).is_empty());
}
