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
        self.now += Duration::from_millis(16);
        self.runtime.handle_pointer_data_packet(
            1,
            1.,
            [PointerData {
                view_id: 1,
                device: 4,
                pointer: POINTER,
                embedder_id,
                physical_position: Offset::new(POINT.x, y),
                physical_delta: Offset::new(0., dy),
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
