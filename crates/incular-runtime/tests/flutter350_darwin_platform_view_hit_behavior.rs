//! Flutter 3.50 platform_view_test.dart: real arena events through fake Darwin hosts.

use std::{cell::Cell, rc::Rc, time::Duration};

use incular_config::{Constraints, TargetPlatform, TextDirection};
use incular_core::{Color, Offset, PointerPhase, Size, time::Instant};
use incular_platform::{PlatformEvent, PlatformViewCommand, PlatformViewHostEvent, PlatformViewId};
use incular_runtime::Runtime;
use incular_widgets::{
    AppKitView, GestureDetector, HitTestBehavior, Listener, PlatformViewHitTestBehavior,
    Positioned, Stack, UiKitView, Widget,
    internal::{PointerData, PointerDataChange},
};

const WINDOW: Size = Size {
    width: 800.,
    height: 600.,
};
const POINT: Offset = Offset::new(50., 50.);
const POINTER: u64 = 11;
const EMBEDDER_DOWN: u64 = 41;

fn native_view(target: TargetPlatform, behavior: Option<PlatformViewHitTestBehavior>) -> Widget {
    if target == TargetPlatform::Ios {
        let view = UiKitView::new("webview").layout_direction(TextDirection::Ltr);
        match behavior {
            Some(behavior) => view.hit_test_behavior(behavior).into(),
            None => view.into(),
        }
    } else {
        let view = AppKitView::new("webview").layout_direction(TextDirection::Ltr);
        match behavior {
            Some(behavior) => view.hit_test_behavior(behavior).into(),
            None => view.into(),
        }
    }
}

struct Fixture {
    runtime: Runtime,
    native: PlatformViewId,
    now: Instant,
}

impl Fixture {
    fn new(target: TargetPlatform, root: impl Into<Widget>) -> Self {
        let mut runtime = Runtime::new(root.into()).unwrap();
        runtime.set_text_target_platform(target);
        let now = Instant::now();
        runtime
            .run_frame_at(Constraints::tight(WINDOW), now)
            .unwrap();
        let commands = runtime.take_platform_view_commands();
        let [PlatformViewCommand::Create { id, view_type, .. }] = commands.as_slice() else {
            panic!("expected one host creation: {commands:?}");
        };
        assert_eq!(view_type, "webview");
        Self {
            runtime,
            native: *id,
            now,
        }
    }

    fn complete_creation(&mut self) {
        let _ = self
            .runtime
            .handle_platform_event(PlatformEvent::PlatformView(PlatformViewHostEvent::Created(
                self.native,
            )));
        self.runtime
            .run_frame_at(Constraints::tight(WINDOW), self.now)
            .unwrap();
        let commands = self.runtime.take_platform_view_commands();
        assert!(
            matches!(commands.as_slice(), [PlatformViewCommand::Place {id, visible:true, ..}]
            if *id == self.native)
        );
    }

    fn send(&mut self, change: PointerDataChange, y: f32, dy: f32, embedder_id: u64) {
        self.send_at(
            change,
            Offset::new(POINT.x, y),
            Offset::new(0., dy),
            embedder_id,
        );
    }

    fn send_at(
        &mut self,
        change: PointerDataChange,
        position: Offset,
        delta: Offset,
        embedder_id: u64,
    ) {
        self.now += Duration::from_millis(16);
        self.runtime.handle_pointer_data_packet(
            1,
            1.,
            [PointerData {
                view_id: 1,
                device: 4,
                pointer: POINTER,
                embedder_id,
                physical_position: position,
                physical_delta: delta,
                ..PointerData::new(change, self.now)
            }],
        );
    }

    fn tap(&mut self) {
        self.send(PointerDataChange::Down, POINT.y, 0., EMBEDDER_DOWN);
        self.send(PointerDataChange::Up, POINT.y, 0., 52);
    }

    fn take(&mut self) -> Vec<PlatformViewCommand> {
        self.runtime.take_platform_view_commands()
    }
}

#[test]
fn mounted_apple_views_route_taps_with_each_hit_test_policy() {
    use PlatformViewHitTestBehavior::{Opaque, Translucent, Transparent};
    for target in [TargetPlatform::Ios, TargetPlatform::MacOs] {
        // None is the real default constructor used by the original opaque case.
        for (policy, native, background) in [
            (Some(Transparent), false, 1),
            (Some(Translucent), true, 1),
            (Some(Opaque), true, 0),
            (None, true, 0),
        ] {
            let hits = Rc::new(Cell::new(0));
            let behind = Listener::new(Widget::box_(WINDOW, Color::WHITE))
                .behavior(HitTestBehavior::Opaque)
                .on_pointer_down({
                    let hits = hits.clone();
                    move |_| hits.set(hits.get() + 1)
                });
            let scene = Stack::new([
                Widget::from(behind),
                Positioned::new(native_view(target, policy))
                    .left(0.)
                    .top(0.)
                    .width(200.)
                    .height(100.)
                    .into(),
            ]);
            let mut fixture = Fixture::new(target, scene);
            fixture.tap();
            assert!(
                fixture.take().is_empty(),
                "{target:?} {policy:?}: not yet created"
            );
            hits.set(0);

            fixture.complete_creation();
            fixture.tap();
            let commands = fixture.take();
            assert_eq!(hits.get(), background, "{target:?} {policy:?}");
            if native {
                let phases: Vec<_> = commands
                    .iter()
                    .map(|command| match command {
                        PlatformViewCommand::Pointer { id, event } if *id == fixture.native => {
                            assert_eq!(event.pointer, POINTER);
                            assert_eq!(event.local_position, POINT);
                            event.phase
                        }
                        _ => panic!("unexpected command for {target:?} {policy:?}: {command:?}"),
                    })
                    .collect();
                assert_eq!(
                    phases,
                    [PointerPhase::Down, PointerPhase::Up],
                    "{target:?} {policy:?}"
                );
            } else if target == TargetPlatform::Ios {
                assert_eq!(
                    commands,
                    [PlatformViewCommand::RejectGesture {
                        id: fixture.native,
                        embedder_id: EMBEDDER_DOWN,
                    }]
                );
            } else {
                assert!(commands.is_empty(), "{target:?} {policy:?}: {commands:?}");
            }
        }
    }
}

#[test]
fn mounted_apple_views_reject_the_original_touch_when_the_parent_drag_wins() {
    for target in [TargetPlatform::Ios, TargetPlatform::MacOs] {
        let parent_drags = Rc::new(Cell::new(0));
        let native = incular_widgets::SizedBox::from_size(Size::new(200., 100.))
            .child(native_view(target, None));
        let root = incular_widgets::Align::new(
            incular_config::Alignment::TOP_LEFT,
            GestureDetector::new(native).on_vertical_drag_start({
                let parent_drags = parent_drags.clone();
                move |_| parent_drags.set(parent_drags.get() + 1)
            }),
        );
        let mut fixture = Fixture::new(target, root);
        fixture.complete_creation();
        fixture.send(PointerDataChange::Down, 50., 0., EMBEDDER_DOWN);
        assert!(
            fixture.take().is_empty(),
            "{target:?}: contested native down stays buffered"
        );
        fixture.send(PointerDataChange::Move, 150., 100., 52);
        fixture.send(PointerDataChange::Up, 150., 0., 63);
        assert_eq!(parent_drags.get(), 1, "{target:?}");
        assert_eq!(
            fixture.take(),
            [PlatformViewCommand::RejectGesture {
                id: fixture.native,
                embedder_id: EMBEDDER_DOWN
            }],
            "{target:?}"
        );
    }
}

fn uikit_with_factory(factory: Option<incular_widgets::ErasedGestureRecognizerFactory>) -> Widget {
    let mut view = UiKitView::new("webview").layout_direction(TextDirection::Ltr);
    if let Some(factory) = factory {
        view = view.gesture_recognizers([factory]);
    }
    incular_widgets::SizedBox::from_size(Size::new(200., 100.))
        .child(view)
        .into()
}

fn top_left(child: impl Into<Widget>) -> Widget {
    incular_widgets::Align::new(incular_config::Alignment::TOP_LEFT, child).into()
}

fn forwarded(fixture: &mut Fixture, expected: &[PointerPhase]) {
    let output = fixture.take();
    let actual: Vec<_> = output
        .iter()
        .map(|command| match command {
            PlatformViewCommand::Pointer { id, event } if *id == fixture.native => {
                assert_eq!(event.pointer, POINTER);
                event.phase
            }
            _ => panic!("not a forwarded event for the original view: {command:?}"),
        })
        .collect();
    assert_eq!(actual, expected);
}

#[test]
fn uikit_recognizer_teams_accept_at_the_same_down_move_deadline_or_release() {
    use PointerDataChange::{Down, Move, Up};
    use PointerPhase::{Down as Pressed, Move as Moved, Up as Released};
    use incular_widgets::internal::GestureCallbacks;
    use incular_widgets::{
        ArenaGestureRecognizer, EagerGestureRecognizer, ErasedGestureRecognizerFactory,
        GestureRecognizerFactoryWithHandlers as Factory, LongPressGestureRecognizer,
        TapGestureRecognizer, VerticalDragGestureRecognizer,
    };

    #[derive(Clone, Copy, Debug)]
    enum Policy {
        Eager,
        Drag,
        LongPress,
        Tap,
        Default,
    }

    for policy in [
        Policy::Eager,
        Policy::Drag,
        Policy::LongPress,
        Policy::Tap,
        Policy::Default,
    ] {
        let factory: Option<ErasedGestureRecognizerFactory> = match policy {
            Policy::Eager => Some(Factory::new(EagerGestureRecognizer::new, |_| {}).into()),
            Policy::Drag => {
                Some(Factory::<VerticalDragGestureRecognizer>::with_initializer(|_| {}).into())
            }
            Policy::LongPress => Some(
                Factory::new(
                    || {
                        ArenaGestureRecognizer::new(LongPressGestureRecognizer::new(
                            GestureCallbacks::default(),
                        ))
                    },
                    |_| {},
                )
                .into(),
            ),
            Policy::Tap => Some(Factory::<TapGestureRecognizer>::with_initializer(|_| {}).into()),
            Policy::Default => None,
        };
        let parent = Rc::new(Cell::new(0));
        let container = GestureDetector::new(uikit_with_factory(factory));
        let container = match policy {
            Policy::LongPress => container.on_long_press({
                let parent = parent.clone();
                move || parent.set(parent.get() + 1)
            }),
            Policy::Default => container.on_long_press(|| {}).on_vertical_drag_start({
                let parent = parent.clone();
                move |_| parent.set(parent.get() + 1)
            }),
            _ => container.on_vertical_drag_start({
                let parent = parent.clone();
                move |_| parent.set(parent.get() + 1)
            }),
        };
        let mut fixture = Fixture::new(TargetPlatform::Ios, top_left(container));
        fixture.complete_creation();
        fixture.send(Down, 50., 0., EMBEDDER_DOWN);
        if matches!(policy, Policy::Eager) {
            forwarded(&mut fixture, &[Pressed]);
        } else {
            forwarded(&mut fixture, &[]);
        }
        match policy {
            Policy::Eager => {
                fixture.send(Move, 150., 100., 52);
                fixture.send(Up, 150., 0., 63);
                forwarded(&mut fixture, &[Moved, Released]);
            }
            Policy::Drag => {
                fixture.send(Move, 150., 100., 52);
                forwarded(&mut fixture, &[Pressed, Moved]);
                fixture.send(Up, 150., 0., 63);
                forwarded(&mut fixture, &[Released]);
            }
            Policy::LongPress => {
                fixture.now += Duration::from_millis(600);
                fixture
                    .runtime
                    .run_frame_at(Constraints::tight(WINDOW), fixture.now)
                    .unwrap();
                forwarded(&mut fixture, &[Pressed]);
                fixture.send(Up, 50., 0., 63);
                forwarded(&mut fixture, &[Released]);
            }
            Policy::Tap | Policy::Default => {
                fixture.send(Up, 50., 0., 63);
                forwarded(&mut fixture, &[Pressed, Released]);
            }
        }
        assert_eq!(parent.get(), 0, "{policy:?}");
    }
}

#[test]
fn rebuilding_a_default_uikit_view_does_not_drop_the_forwarded_release() {
    use PointerDataChange::{Down, Move, Up};
    let scene = || top_left(uikit_with_factory(None));
    let mut fixture = Fixture::new(TargetPlatform::Ios, scene());
    fixture.complete_creation();
    fixture.send(Down, 50., 0., EMBEDDER_DOWN);
    fixture.send(Move, 150., 100., 52);
    forwarded(&mut fixture, &[PointerPhase::Down, PointerPhase::Move]);
    fixture
        .runtime
        .schedule_update(fixture.runtime.tree().root().unwrap(), scene())
        .unwrap();
    fixture
        .runtime
        .run_frame_at(Constraints::tight(WINDOW), fixture.now)
        .unwrap();
    forwarded(&mut fixture, &[]);
    fixture.send(Up, 150., 0., 63);
    forwarded(&mut fixture, &[PointerPhase::Up]);
}

#[test]
fn rebuilding_uikit_with_the_same_recognizer_reuses_both_it_and_the_pending_touch() {
    use PointerDataChange::{Down, Move, Up};
    use incular_widgets::{
        EagerGestureRecognizer, GestureRecognizerFactoryWithHandlers as Factory,
    };
    let constructions = Rc::new(Cell::new(0));
    let scene = |policy| {
        let factory = Factory::new(
            {
                let constructions = constructions.clone();
                move || {
                    constructions.set(constructions.get() + 1);
                    EagerGestureRecognizer::new()
                }
            },
            |_| {},
        );
        top_left(
            incular_widgets::SizedBox::from_size(Size::new(200., 100.)).child(
                UiKitView::new("webview")
                    .layout_direction(TextDirection::Ltr)
                    .hit_test_behavior(policy)
                    .gesture_recognizers([factory]),
            ),
        )
    };
    let mut fixture = Fixture::new(
        TargetPlatform::Ios,
        scene(PlatformViewHitTestBehavior::Opaque),
    );
    fixture.complete_creation();
    assert_eq!(constructions.get(), 1);
    fixture.send(Down, 50., 0., EMBEDDER_DOWN);
    fixture.send(Move, 150., 100., 52);
    forwarded(&mut fixture, &[PointerPhase::Down, PointerPhase::Move]);
    fixture
        .runtime
        .schedule_update(
            fixture.runtime.tree().root().unwrap(),
            scene(PlatformViewHitTestBehavior::Translucent),
        )
        .unwrap();
    fixture
        .runtime
        .run_frame_at(Constraints::tight(WINDOW), fixture.now)
        .unwrap();
    assert_eq!(constructions.get(), 1);
    forwarded(&mut fixture, &[]);
    fixture.send(Up, 150., 0., 63);
    forwarded(&mut fixture, &[PointerPhase::Up]);
}

#[test]
fn siblings_block_uikit_before_its_native_arena_joins() {
    use incular_widgets::{SizedBox, internal::TranslationController};
    let translate = |y, child: Widget| {
        let controller = TranslationController::new();
        controller.set_offset(Offset::new(0., y));
        Widget::translate(controller, child)
    };
    for translated in [false, true] {
        let surface = native_view(TargetPlatform::Ios, None);
        let (view, shield): (Widget, Widget) = if translated {
            (
                translate(
                    100.,
                    SizedBox::from_size(Size::new(300., 500.))
                        .child(surface)
                        .into(),
                ),
                translate(500., Widget::box_(Size::new(300., 100.), Color::WHITE)),
            )
        } else {
            (
                surface,
                Positioned::new(incular_widgets::ColoredBox::new(
                    Color::WHITE,
                    SizedBox::square(100.),
                ))
                .left(0.)
                .top(0.)
                .width(100.)
                .height(100.)
                .into(),
            )
        };
        let stack = Stack::new([view, shield]);
        let mut fixture = Fixture::new(
            TargetPlatform::Ios,
            if translated {
                top_left(SizedBox::from_size(Size::new(300., 600.)).child(stack))
            } else {
                Widget::from(stack)
            },
        );
        fixture.complete_creation();
        let point = if translated {
            Offset::new(150., 550.)
        } else {
            POINT
        };
        assert!(!fixture.runtime.hit_test_contains_platform_view(point));
        fixture.send_at(PointerDataChange::Down, point, Offset::ZERO, EMBEDDER_DOWN);
        fixture.send_at(PointerDataChange::Up, point, Offset::ZERO, 63);
        assert_eq!(
            fixture.take(),
            [PlatformViewCommand::RejectGesture {
                id: fixture.native,
                embedder_id: EMBEDDER_DOWN,
            }],
            "only the original native identity is rejected; translated={translated}",
        );

        let right = if translated { 300. } else { WINDOW.width };
        let edge = Offset::new(right, point.y);
        fixture.send_at(PointerDataChange::Down, edge, Offset::ZERO, EMBEDDER_DOWN);
        fixture.send_at(PointerDataChange::Up, edge, Offset::ZERO, 64);
        assert!(
            fixture.take().is_empty(),
            "the physical right edge is outside"
        );

        fixture.send_at(PointerDataChange::Down, point, Offset::ZERO, 0);
        fixture.send_at(PointerDataChange::Up, point, Offset::ZERO, 65);
        assert!(
            fixture.take().is_empty(),
            "zero is not an addressable native touch"
        );
    }
}
