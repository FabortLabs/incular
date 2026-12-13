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
            } else {
                assert_eq!(
                    commands,
                    [PlatformViewCommand::RejectGesture {
                        id: fixture.native,
                        embedder_id: EMBEDDER_DOWN,
                    }]
                );
            }
        }
    }
}

#[test]
fn mounted_apple_views_reject_the_original_touch_when_the_parent_drag_wins() {
    for (target, down_identity) in [TargetPlatform::Ios, TargetPlatform::MacOs]
        .into_iter()
        .flat_map(|target| [(target, EMBEDDER_DOWN), (target, 0)])
    {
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
        fixture.send(PointerDataChange::Down, 50., 0., down_identity);
        assert!(
            fixture.take().is_empty(),
            "{target:?}: contested native down stays buffered"
        );
        fixture.send(PointerDataChange::Move, 150., 100., 52);
        fixture.send(PointerDataChange::Up, 150., 0., 63);
        assert_eq!(parent_drags.get(), 1, "{target:?}");
        let rejection = if down_identity == 0 {
            PlatformViewCommand::RejectCurrentDarwinGesture { id: fixture.native }
        } else {
            PlatformViewCommand::RejectGesture {
                id: fixture.native,
                embedder_id: down_identity,
            }
        };
        assert_eq!(
            fixture.take(),
            [rejection],
            "{target:?}; Down identity {down_identity}"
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
        assert_eq!(
            fixture.take(),
            [PlatformViewCommand::RejectCurrentDarwinGesture { id: fixture.native }],
            "Darwin rejects the current touch even without an Android-style gesture ID",
        );
    }
}

fn finish_darwin_command<T>(future: impl std::future::Future<Output = T>) -> T {
    use std::{
        pin::pin,
        task::{Context, Poll, Waker},
    };
    match pin!(future)
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    {
        Poll::Ready(result) => result,
        Poll::Pending => panic!("the mock Darwin transport completes immediately"),
    }
}

#[test]
fn darwin_global_pointer_rejection_requires_a_laid_out_surface() {
    use incular_core::PointerDeviceKind;
    use incular_platform::{
        FlutterDarwinViewGestures, FlutterMockHandler, FlutterMockMessenger,
        message_codecs::{MessageValue, MethodCall, StandardMethodCodec},
    };
    use incular_widgets::{
        RawPointerEvent,
        internal::{PointerHitTest, WidgetTree},
    };

    for target in [TargetPlatform::Ios, TargetPlatform::MacOs] {
        let mut tree = WidgetTree::new();
        let root = tree.mount(native_view(target, None)).unwrap();
        tree.layout(Constraints::tight(Size::ZERO)).unwrap();
        let placements = tree.platform_view_placements();
        let [placement] = placements.as_slice() else {
            panic!("the mounted Darwin view queues layoutless creation");
        };
        let controller = placement.controller.clone();
        assert!(matches!(
            controller.take_commands().as_slice(),
            [PlatformViewCommand::Create {
                initial_layout: None,
                ..
            }]
        ));
        controller.acknowledge_creation();
        tree.update(root, native_view(target, None)).unwrap();
        assert!(controller.is_created());
        let render = tree
            .render_id(root)
            .expect("the acknowledged surface mounted");
        assert_eq!(tree.render_needs_layout(render), Some(true), "{target:?}");

        let down = |point| {
            RawPointerEvent::new(
                0,
                0,
                PointerDeviceKind::Touch,
                0,
                point,
                PointerPhase::Down,
                Instant::now(),
            )
        };
        let point = Offset::new(10., 10.);
        // The Flutter rendering originals call the global router directly,
        // so no render object received this contact through normal hit testing.
        let no_hit = PointerHitTest::default();
        tree.reject_unrouted_platform_view_touches(&no_hit, down(point));
        assert!(
            controller.take_commands().is_empty(),
            "no laid-out surface: {target:?}"
        );

        tree.layout(Constraints::tight(Size::new(100., 100.)))
            .unwrap();
        assert_eq!(tree.render_needs_layout(render), Some(false), "{target:?}");
        let placed = tree.platform_view_placements();
        assert_eq!(placed.len(), 1);
        assert_eq!(placed[0].controller.id(), controller.id());
        assert_eq!(placed[0].bounds.size, Size::new(100., 100.));
        tree.reject_unrouted_platform_view_touches(&no_hit, down(point));
        let commands = controller.take_commands();
        assert_eq!(
            commands,
            [PlatformViewCommand::RejectCurrentDarwinGesture {
                id: controller.id()
            }],
            "the Darwin host rejects its current touch even when the default event has no ID: {target:?}",
        );

        let calls = Rc::new(Cell::new(0));
        let counted = calls.clone();
        let mut messenger = FlutterMockMessenger::default();
        let id = i64::try_from(controller.id().0).unwrap();
        messenger.set_mock_message_handler(
            "flutter/platform_views",
            Some(FlutterMockHandler::binary(move |payload| {
                assert_eq!(
                    StandardMethodCodec::decode_method_call(&payload.unwrap()).unwrap(),
                    MethodCall {
                        method: "rejectGesture".into(),
                        arguments: MessageValue::Map(vec![(
                            MessageValue::String("id".into()),
                            MessageValue::Int(id)
                        ),]),
                    },
                );
                counted.set(counted.get() + 1);
                std::future::ready(Some(
                    StandardMethodCodec::encode_success_envelope(&MessageValue::Null).unwrap(),
                ))
            })),
        );
        let mut host = FlutterDarwinViewGestures::new(messenger);
        assert!(finish_darwin_command(host.dispatch_rejection(&commands[0])).unwrap());
        assert_eq!(calls.get(), 1);
        assert!(
            finish_darwin_command(
                host.dispatch_rejection(&PlatformViewCommand::RejectGesture {
                    id: controller.id(),
                    embedder_id: EMBEDDER_DOWN,
                })
            )
            .unwrap()
        );
        assert_eq!(
            calls.get(),
            2,
            "Darwin never encodes an Android-style gestureId"
        );

        let hit = tree.pointer_hit_test(point);
        tree.reject_unrouted_platform_view_touches(&hit, down(point));
        tree.reject_unrouted_platform_view_touches(&no_hit, down(Offset::new(100., 10.)));
        assert!(
            controller.take_commands().is_empty(),
            "routed and exterior controls: {target:?}"
        );
    }
}

#[test]
fn accepted_uikit_pointer_sends_one_view_only_acceptance_to_the_native_interceptor() {
    use incular_platform::{
        FlutterDarwinViewGestures, FlutterMockHandler, FlutterMockMessenger,
        message_codecs::{MessageValue, MethodCall, StandardMethodCodec},
    };

    for competitor in [false, true] {
        let view = top_left(native_view(TargetPlatform::Ios, None));
        let drag_count = Rc::new(Cell::new(0));
        let scope = if competitor {
            let recorded = drag_count.clone();
            GestureDetector::new(view)
                .on_vertical_drag_start(move |_| recorded.set(recorded.get() + 1))
                .on_long_press(|| {})
                .into()
        } else {
            view
        };
        let mut fixture = Fixture::new(TargetPlatform::Ios, scope);
        fixture.complete_creation();
        let native_id = fixture.native;
        let calls = Rc::new(Cell::new(0));
        let observed = calls.clone();
        let mut messenger = FlutterMockMessenger::default();
        messenger.set_mock_message_handler(
            "flutter/platform_views",
            Some(FlutterMockHandler::binary(move |bytes| {
                assert_eq!(
                    StandardMethodCodec::decode_method_call(&bytes.unwrap()).unwrap(),
                    MethodCall {
                        method: "acceptGesture".into(),
                        arguments: MessageValue::Map(vec![(
                            MessageValue::String("id".into()),
                            MessageValue::Int(native_id.0.try_into().unwrap())
                        )]),
                    },
                );
                observed.set(observed.get() + 1);
                std::future::ready(Some(
                    StandardMethodCodec::encode_success_envelope(&MessageValue::Null).unwrap(),
                ))
            })),
        );
        let mut host = FlutterDarwinViewGestures::new(messenger);
        fixture.send(PointerDataChange::Down, POINT.y, 0., EMBEDDER_DOWN);
        let down = fixture.take();
        for command in &down {
            finish_darwin_command(host.dispatch_acceptance(command)).unwrap();
        }
        assert_eq!(calls.get(), usize::from(!competitor));
        fixture.send(PointerDataChange::Up, POINT.y, 0., EMBEDDER_DOWN + 1);
        let up = fixture.take();
        for command in &up {
            finish_darwin_command(host.dispatch_acceptance(command)).unwrap();
        }
        assert_eq!(
            calls.get(),
            1,
            "each arena acceptance releases one native gesture"
        );
        assert_eq!(
            down.len() + up.len(),
            2,
            "only one Down and one Up were forwarded"
        );
        assert_eq!(drag_count.get(), 0);
    }
}

#[test]
fn detaching_uikit_rejects_an_unaccepted_contact_before_dispose_without_echoing_release() {
    for (competing_parent, host_cancelled, embedder_id) in [
        (false, false, 0),
        (true, false, 0),
        (true, false, EMBEDDER_DOWN),
        (true, true, 0),
    ] {
        let view = native_view(TargetPlatform::Ios, None);
        let child = if competing_parent {
            GestureDetector::new(view)
                .on_vertical_drag_start(|_| {})
                .on_long_press(|| {})
                .into()
        } else {
            view
        };
        let mut fixture = Fixture::new(TargetPlatform::Ios, top_left(child));
        fixture.complete_creation();

        fixture.send(PointerDataChange::Down, POINT.y, 0., embedder_id);
        let down = fixture.take();
        if competing_parent {
            assert!(down.is_empty());
        } else {
            assert!(
                matches!(down.as_slice(), [PlatformViewCommand::Pointer { id, event }]
                if *id == fixture.native && event.phase == PointerPhase::Down)
            );
        }
        if host_cancelled {
            fixture.send(PointerDataChange::Cancel, POINT.y, 0., 0);
            assert!(
                fixture.take().is_empty(),
                "a host Cancel does not echo a rejection"
            );
        }

        fixture
            .runtime
            .schedule_update(
                fixture.runtime.tree().root().unwrap(),
                top_left(incular_widgets::SizedBox::expand()),
            )
            .unwrap();
        fixture
            .runtime
            .run_frame_at(Constraints::tight(WINDOW), fixture.now)
            .unwrap();
        let mut expected = Vec::new();
        if competing_parent && !host_cancelled {
            expected.push(if embedder_id == 0 {
                PlatformViewCommand::RejectCurrentDarwinGesture { id: fixture.native }
            } else {
                PlatformViewCommand::RejectGesture {
                    id: fixture.native,
                    embedder_id,
                }
            });
        }
        expected.push(PlatformViewCommand::Dispose { id: fixture.native });
        assert_eq!(
            fixture.take(),
            expected,
            "competing parent: {competing_parent}, host cancelled: {host_cancelled}, embedder ID: {embedder_id}"
        );
        fixture.send(PointerDataChange::Up, POINT.y, 0., 0);
        assert!(
            fixture.take().is_empty(),
            "a late release cannot reach a retired view"
        );
    }
}

#[test]
fn replacing_uikit_factory_types_rejects_pending_touch_without_recreating_native_view() {
    use incular_widgets::{
        EagerGestureRecognizer, GestureRecognizerFactoryWithHandlers as Factory,
    };

    let constructed = Rc::new(Cell::new(0));
    let tree = |eager: bool| {
        let mut view = UiKitView::new("webview").layout_direction(TextDirection::Ltr);
        if eager {
            let constructed = constructed.clone();
            view = view.gesture_recognizers([Factory::new(
                move || {
                    constructed.set(constructed.get() + 1);
                    EagerGestureRecognizer::new()
                },
                |_| {},
            )]);
        }
        top_left(
            GestureDetector::new(view)
                .on_vertical_drag_start(|_| {})
                .on_long_press(|| {}),
        )
    };
    let mut fixture = Fixture::new(TargetPlatform::Ios, tree(false));
    fixture.complete_creation();
    fixture.send(PointerDataChange::Down, POINT.y, 0., 0);
    assert!(fixture.take().is_empty());

    fixture
        .runtime
        .schedule_update(fixture.runtime.tree().root().unwrap(), tree(true))
        .unwrap();
    fixture
        .runtime
        .run_frame_at(Constraints::tight(WINDOW), fixture.now)
        .unwrap();
    assert_eq!(constructed.get(), 1);
    assert_eq!(
        fixture.take(),
        [PlatformViewCommand::RejectCurrentDarwinGesture { id: fixture.native }]
    );
    fixture.send(PointerDataChange::Up, POINT.y, 0., 0);
    assert!(
        fixture.take().is_empty(),
        "the old contact never enters the new recognizer"
    );

    fixture.send(PointerDataChange::Down, POINT.y, 0., 0);
    assert!(matches!(
        fixture.take().as_slice(), [PlatformViewCommand::Pointer { id, event }]
        if *id == fixture.native && event.phase == PointerPhase::Down
    ));
    fixture.send(PointerDataChange::Up, POINT.y, 0., 0);
    assert!(matches!(
        fixture.take().as_slice(), [PlatformViewCommand::Pointer { id, event }]
        if *id == fixture.native && event.phase == PointerPhase::Up
    ));
}

#[test]
fn changing_uikit_view_type_retires_its_held_touch_without_delivering_it_to_the_new_view() {
    let tree = |view_type| {
        top_left(
            GestureDetector::new(
                incular_widgets::SizedBox::from_size(Size::new(200., 100.))
                    .child(UiKitView::new(view_type).layout_direction(TextDirection::Ltr)),
            )
            .on_vertical_drag_start(|_| {})
            .on_long_press(|| {}),
        )
    };
    let mut fixture = Fixture::new(TargetPlatform::Ios, tree("webview"));
    fixture.complete_creation();
    let old = fixture.native;
    fixture.send(PointerDataChange::Down, POINT.y, 0., 0);
    assert!(fixture.take().is_empty());

    fixture
        .runtime
        .schedule_update(fixture.runtime.tree().root().unwrap(), tree("map"))
        .unwrap();
    fixture
        .runtime
        .run_frame_at(Constraints::tight(WINDOW), fixture.now)
        .unwrap();
    let swap = fixture.take();
    let [
        PlatformViewCommand::Create {
            id: new, view_type, ..
        },
        PlatformViewCommand::RejectCurrentDarwinGesture { id: rejected },
        PlatformViewCommand::Dispose { id: disposed },
    ] = swap.as_slice()
    else {
        panic!("expected one creation and address-correct retirement: {swap:?}");
    };
    assert_eq!(view_type, "map");
    assert_eq!((*rejected, *disposed), (old, old));
    assert_ne!(*new, old);
    fixture.native = *new;
    fixture.complete_creation();

    fixture.send(PointerDataChange::Up, POINT.y, 0., 0);
    forwarded(&mut fixture, &[]);
    fixture.send(PointerDataChange::Down, POINT.y, 0., 0);
    forwarded(&mut fixture, &[]);
    fixture.send(PointerDataChange::Up, POINT.y, 0., 0);
    forwarded(&mut fixture, &[PointerPhase::Down, PointerPhase::Up]);
}
