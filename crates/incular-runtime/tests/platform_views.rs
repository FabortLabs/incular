//! Flutter's platform view placement (support-001): after each frame the
//! runtime reports where every mounted platform view is, with the commands
//! its controller queued, and hides views that leave the tree.

use incular_config::{Constraints, EdgeInsets, TextDirection};
use incular_core::{Offset, PointerDeviceKind, PointerPhase, Rect, Size};
use incular_platform::{
    PlatformEvent, PlatformOperationErrorKind, PlatformViewCommand, PlatformViewPointerEvent,
};
use incular_runtime::Runtime;
use incular_widgets::{Padding, PlatformViewController, PlatformViewSurface, SizedBox, Widget};

fn constraints() -> Constraints {
    Constraints::tight(Size::new(200., 120.))
}

fn padded(controller: &PlatformViewController, padding: f32) -> Widget {
    Padding::new(
        EdgeInsets::all(padding),
        PlatformViewSurface::new(controller.clone()),
    )
    .into()
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(width, height))
}

fn place(controller: &PlatformViewController, bounds: Rect, visible: bool) -> PlatformViewCommand {
    PlatformViewCommand::Place {
        id: controller.id(),
        bounds,
        visible_bounds: bounds,
        visible,
    }
}

#[test]
fn mounted_views_are_created_placed_moved_hidden_and_disposed() {
    let view = PlatformViewController::new("web", Vec::new(), TextDirection::Ltr);
    let mut runtime = Runtime::new(padded(&view, 10.)).unwrap();
    runtime.run_frame(constraints()).unwrap();
    let commands = runtime.take_platform_view_commands();
    assert!(matches!(&commands[0], PlatformViewCommand::Create { id, .. } if *id == view.id()));
    let first = rect(10., 10., 180., 100.);
    assert_eq!(commands[1..], [place(&view, first, true)]);

    // An unchanged frame sends nothing; a move sends the new placement.
    runtime.request_frame();
    runtime.run_frame(constraints()).unwrap();
    assert!(runtime.take_platform_view_commands().is_empty());
    let root = runtime.tree().root().expect("root");
    runtime.schedule_update(root, padded(&view, 20.)).unwrap();
    runtime.run_frame(constraints()).unwrap();
    assert_eq!(
        runtime.take_platform_view_commands(),
        [place(&view, rect(20., 20., 160., 80.), true)]
    );

    // Pointers forwarded between frames reach the host on the next take.
    view.dispatch_pointer_event(PlatformViewPointerEvent {
        pointer: 1,
        kind: PointerDeviceKind::Touch,
        phase: PointerPhase::Down,
        local_position: Offset::new(3., 4.),
        buttons: 1,
        embedder_id: 0,
    });
    assert!(matches!(
        runtime.take_platform_view_commands()[..],
        [PlatformViewCommand::Pointer { .. }]
    ));

    // A view that leaves the tree is hidden, then disposed by its owner.
    runtime
        .schedule_update(
            root,
            Padding::new(EdgeInsets::all(20.), SizedBox::new()).into(),
        )
        .unwrap();
    runtime.run_frame(constraints()).unwrap();
    assert_eq!(
        runtime.take_platform_view_commands(),
        [place(&view, rect(20., 20., 160., 80.), false)]
    );
    view.dispose();
    assert_eq!(
        runtime.take_platform_view_commands(),
        [PlatformViewCommand::Dispose { id: view.id() }]
    );
    view.clear_focus();
    assert!(runtime.take_platform_view_commands().is_empty());
}

fn native_view() -> PlatformViewController {
    PlatformViewController::new("fixture view", Vec::new(), TextDirection::Ltr)
}

fn mount_view(view: &PlatformViewController) -> Runtime {
    Runtime::new(PlatformViewSurface::new(view.clone()).into()).unwrap()
}

#[test]
fn platform_view_fills_largest_allowed_size_after_constraints_change() {
    let view = native_view();
    let mut runtime = mount_view(&view);
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let _ = runtime.take_platform_view_commands();
    runtime
        .run_frame(Constraints::new(50., 100., 50., 100.))
        .unwrap();
    let expected = rect(0., 0., 100., 100.);
    assert_eq!(
        runtime.tree().platform_view_placements()[0].bounds,
        expected
    );
    assert_eq!(
        runtime.take_platform_view_commands(),
        [place(&view, expected, true)]
    );
}

#[test]
fn platform_view_hover_dispatches_through_the_mounted_controller() {
    use incular_core::{InputEvent, PointerSampleMetadata};
    use incular_platform::{HoverDeviceChange, HoverDeviceEvent, PlatformEvent};
    let view = native_view();
    let mut runtime = mount_view(&view);
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let _ = runtime.take_platform_view_commands();
    let hover = Offset::new(10., 10.);
    for (position, change) in [
        (Offset::ZERO, HoverDeviceChange::Added),
        (hover, HoverDeviceChange::Removed),
    ] {
        if change == HoverDeviceChange::Removed {
            let _ = runtime.handle_input(InputEvent::PointerWithMetadata {
                pointer: 0,
                device: 0,
                kind: PointerDeviceKind::Mouse,
                buttons: 0,
                button: None,
                sample: PointerSampleMetadata::default(),
                phase: PointerPhase::Move,
                position: hover,
            });
        }
        let _ = runtime.handle_platform_event(PlatformEvent::HoverDevice(HoverDeviceEvent {
            pointer: 0,
            device: 0,
            kind: PointerDeviceKind::Mouse,
            position,
            change,
        }));
    }
    assert_eq!(
        runtime.take_platform_view_commands(),
        [PlatformViewCommand::Pointer {
            id: view.id(),
            event: PlatformViewPointerEvent {
                pointer: 0,
                kind: PointerDeviceKind::Mouse,
                phase: PointerPhase::Move,
                local_position: hover,
                buttons: 0,
                embedder_id: 0,
            }
        }]
    );
}

#[test]
fn a_view_that_wins_a_touch_gets_the_hosts_number_for_every_event() {
    use incular_core::{InputEvent, PointerSampleMetadata, time::Instant};
    use incular_platform::PlatformEvent;
    let view = native_view();
    let mut runtime = mount_view(&view);
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let _ = runtime.take_platform_view_commands();
    for (phase, embedder_id) in [
        (PointerPhase::Down, 41),
        (PointerPhase::Move, 42),
        (PointerPhase::Up, 43),
    ] {
        let _ = runtime.handle_platform_event(PlatformEvent::InputAt {
            input: InputEvent::PointerWithMetadata {
                pointer: 1,
                device: 0,
                kind: PointerDeviceKind::Touch,
                buttons: u32::from(phase != PointerPhase::Up),
                button: None,
                sample: PointerSampleMetadata::default(),
                phase,
                position: Offset::new(10., 10.),
            },
            time: Instant::now(),
            embedder_id,
        });
    }
    let numbers: Vec<_> = runtime
        .take_platform_view_commands()
        .into_iter()
        .filter_map(|command| match command {
            PlatformViewCommand::Pointer { event, .. } => Some((event.phase, event.embedder_id)),
            _ => None,
        })
        .collect();
    assert_eq!(
        numbers,
        [
            (PointerPhase::Down, 41),
            (PointerPhase::Move, 42),
            (PointerPhase::Up, 43),
        ]
    );
}

#[test]
fn attached_but_unlaid_view_does_not_report_a_screen_offset() {
    let view = native_view();
    let mut runtime = mount_view(&view);
    assert!(runtime.take_platform_view_commands().is_empty());

    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let commands = runtime.take_platform_view_commands();
    assert!(matches!(
        commands.as_slice(),
        [
            PlatformViewCommand::Create { .. },
            PlatformViewCommand::Place { .. }
        ]
    ));
    assert_eq!(commands[1], place(&view, rect(0., 0., 800., 600.), true));
}

#[test]
fn swapping_controller_before_first_layout_reports_no_premature_size() {
    let old = native_view();
    let view = native_view();
    let mut runtime = mount_view(&old);
    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root, PlatformViewSurface::new(view.clone()).into())
        .unwrap();
    assert!(runtime.take_platform_view_commands().is_empty());

    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let commands = runtime.take_platform_view_commands();
    assert!(
        matches!(commands.as_slice(), [PlatformViewCommand::Create { id, .. }, PlatformViewCommand::Place { .. }] if *id == view.id())
    );
    assert_eq!(commands[1], place(&view, rect(0., 0., 800., 600.), true));
}

#[test]
fn a_zero_size_view_waits_for_nonempty_layout_before_creating_on_the_host() {
    use incular_config::Alignment;
    use incular_widgets::Align;

    let view = PlatformViewController::new("webview", vec![1, 2], TextDirection::Ltr);
    let scene = |width, height| -> Widget {
        Align::new(
            Alignment::CENTER,
            SizedBox::new()
                .width(width)
                .height(height)
                .child(PlatformViewSurface::new(view.clone())),
        )
        .into()
    };
    let mut runtime = Runtime::new(scene(0., 0.)).unwrap();
    let full = Constraints::tight(Size::new(800., 600.));
    let root = runtime.tree().root().unwrap();
    for (width, height) in [(0., 0.), (200., 0.), (0., 100.)] {
        runtime.schedule_update(root, scene(width, height)).unwrap();
        runtime.run_frame(full).unwrap();
        assert!(
            runtime.take_platform_view_commands().is_empty(),
            "{width}×{height} must not create or place a platform view",
        );
    }

    runtime.schedule_update(root, scene(200., 100.)).unwrap();
    runtime.run_frame(full).unwrap();
    assert_eq!(
        runtime.take_platform_view_commands(),
        [
            PlatformViewCommand::Create {
                id: view.id(),
                view_type: "webview".to_owned(),
                creation_params: vec![1, 2],
                layout_direction: TextDirection::Ltr,
                initial_layout: Some(rect(300., 250., 200., 100.)),
            },
            place(&view, rect(300., 250., 200., 100.), true),
        ],
    );
    runtime.run_frame(full).unwrap();
    assert!(runtime.take_platform_view_commands().is_empty());
    runtime.schedule_update(root, scene(0., 100.)).unwrap();
    runtime.run_frame(full).unwrap();
    assert_eq!(
        runtime.take_platform_view_commands(),
        [place(&view, rect(300., 250., 200., 100.), false)],
    );
    runtime.schedule_update(root, scene(200., 100.)).unwrap();
    runtime.run_frame(full).unwrap();
    assert_eq!(
        runtime.take_platform_view_commands(),
        [place(&view, rect(300., 250., 200., 100.), true)],
    );
}

fn touch(runtime: &mut Runtime, position: Offset, phase: PointerPhase) {
    use incular_core::{InputEvent, PointerSampleMetadata};
    let _ = runtime.handle_input(InputEvent::PointerWithMetadata {
        pointer: 0,
        device: 0,
        kind: PointerDeviceKind::Touch,
        buttons: u32::from(matches!(phase, PointerPhase::Down | PointerPhase::Move)),
        button: None,
        sample: PointerSampleMetadata::default(),
        phase,
        position,
    });
}

#[test]
fn mounted_platform_hit_modes_forward_only_the_expected_touch_paths() {
    use incular_widgets::{
        HitTestBehavior, Listener, PlatformViewHitTestBehavior, Positioned, Stack,
    };
    use std::{cell::Cell, rc::Rc};

    for (behavior, host_receives, sibling_receives) in [
        (PlatformViewHitTestBehavior::Transparent, false, true),
        (PlatformViewHitTestBehavior::Translucent, true, true),
        (PlatformViewHitTestBehavior::Opaque, true, false),
    ] {
        let count = Rc::new(Cell::new(0));
        let background = Listener::new(SizedBox::expand())
            .behavior(HitTestBehavior::Opaque)
            .on_pointer_down({
                let count = count.clone();
                move |_| count.set(count.get() + 1)
            });
        let view = PlatformViewController::new("webview", Vec::new(), TextDirection::Ltr);
        let mut front = PlatformViewSurface::new(view.clone());
        if behavior != PlatformViewHitTestBehavior::Opaque {
            front = front.hit_test_behavior(behavior);
        }
        let front = Positioned::new(front)
            .left(0.)
            .top(0.)
            .width(200.)
            .height(100.);
        let mut runtime =
            Runtime::new(Stack::new([Widget::from(background), front.into()]).into()).unwrap();
        runtime
            .run_frame(Constraints::tight(Size::new(800., 600.)))
            .unwrap();
        let _ = runtime.take_platform_view_commands();
        let point = Offset::new(50., 50.);
        touch(&mut runtime, point, PointerPhase::Down);
        let after_down = runtime.take_platform_view_commands();
        assert_eq!(count.get(), u32::from(sibling_receives), "{behavior:?}");
        if host_receives {
            assert!(
                matches!(after_down.as_slice(), [PlatformViewCommand::Pointer { id, event }]
                    if *id == view.id() && event.phase == PointerPhase::Down && event.local_position == point
                ),
                "{behavior:?}: {after_down:?}"
            );
        } else {
            assert!(after_down.is_empty(), "{behavior:?}: {after_down:?}");
        }
        touch(&mut runtime, point, PointerPhase::Up);
        assert_eq!(
            runtime.take_platform_view_commands().len(),
            usize::from(host_receives)
        );
    }
}

#[test]
fn mounted_platform_view_forwards_touch_in_its_local_coordinates() {
    use incular_widgets::{Positioned, Stack};
    let view = PlatformViewController::new("webview", Vec::new(), TextDirection::Ltr);
    let front = Positioned::new(PlatformViewSurface::new(view.clone()))
        .left(10.)
        .top(10.)
        .width(200.)
        .height(100.);
    let mut runtime = Runtime::new(Stack::new([Widget::from(front)]).into()).unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let _ = runtime.take_platform_view_commands();

    for phase in [PointerPhase::Down, PointerPhase::Up] {
        touch(&mut runtime, Offset::new(50., 50.), phase);
    }
    let commands = runtime.take_platform_view_commands();
    let events: Vec<_> = commands
        .iter()
        .map(|command| match command {
            PlatformViewCommand::Pointer { id, event } if *id == view.id() => {
                (event.phase, event.local_position)
            }
            unexpected => panic!("unexpected event: {unexpected:?}"),
        })
        .collect();
    let local = Offset::new(40., 40.);
    assert_eq!(
        events,
        [(PointerPhase::Down, local), (PointerPhase::Up, local)]
    );
}

#[test]
fn a_laid_out_clipped_view_creates_but_a_disposed_unlaid_view_never_does() {
    use incular_widgets::{Positioned, Stack};

    let view = native_view();
    let controller = view.clone();
    let behind_clip = Positioned::new(PlatformViewSurface::new(controller))
        .left(210.)
        .top(5.)
        .width(80.)
        .height(40.);
    let mut runtime = Runtime::new(Stack::new([Widget::from(behind_clip)]).into()).unwrap();
    runtime.run_frame(constraints()).unwrap();
    let commands = runtime.take_platform_view_commands();
    assert!(matches!(
        commands.as_slice(),
        [
            PlatformViewCommand::Create { id, .. },
            PlatformViewCommand::Place { visible: false, bounds, .. },
        ] if *id == view.id() && *bounds == rect(210., 5., 80., 40.)
    ));

    let view = native_view();
    let mut runtime = mount_view(&view);
    runtime.run_frame(Constraints::tight(Size::ZERO)).unwrap();
    assert!(runtime.take_platform_view_commands().is_empty());
    view.dispose();
    runtime.run_frame(constraints()).unwrap();
    assert!(runtime.take_platform_view_commands().is_empty());
}

#[test]
fn parent_vertical_drag_can_win_without_leaking_a_pointer_to_the_platform_view() {
    use incular_widgets::{GestureDetector, Positioned, Stack};
    use std::{cell::Cell, rc::Rc};

    let view = PlatformViewController::new("webview", Vec::new(), TextDirection::Ltr);
    let started = Rc::new(Cell::new(0));
    let parent = GestureDetector::new(PlatformViewSurface::new(view)).on_vertical_drag_start({
        let started = started.clone();
        move |_| started.set(started.get() + 1)
    });
    let child = Positioned::new(parent)
        .left(10.)
        .top(10.)
        .width(200.)
        .height(100.);
    let root = Stack::new([Widget::from(child)]);
    let mut runtime = Runtime::new(root.into()).unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let _ = runtime.take_platform_view_commands();

    let down = Offset::new(50., 50.);
    let after_drag = Offset::new(50., 150.);
    touch(&mut runtime, down, PointerPhase::Down);
    let down_commands = runtime.take_platform_view_commands();
    touch(&mut runtime, after_drag, PointerPhase::Move);
    touch(&mut runtime, after_drag, PointerPhase::Up);
    let rest = runtime.take_platform_view_commands();
    assert_eq!(started.get(), 1);
    assert!(
        down_commands.is_empty() && rest.is_empty(),
        "losing platform view must never receive the stream: {down_commands:?} {rest:?}"
    );
}

#[test]
fn the_platform_view_waits_for_sweep_when_the_parent_also_contends_for_a_tap() {
    use incular_config::Alignment;
    use incular_widgets::{Align, GestureDetector};
    use std::{cell::Cell, rc::Rc};

    let view = PlatformViewController::new("webview", Vec::new(), TextDirection::Ltr);
    let taps = Rc::new(Cell::new(0));
    let slot = SizedBox::new()
        .width(200.)
        .height(100.)
        .child(PlatformViewSurface::new(view.clone()));
    let parent = GestureDetector::new(slot).on_tap({
        let taps = taps.clone();
        move || taps.set(taps.get() + 1)
    });
    let mut runtime = Runtime::new(Align::new(Alignment::CENTER, parent).into()).unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let _ = runtime.take_platform_view_commands();

    let point = Offset::new(400., 300.);
    touch(&mut runtime, point, PointerPhase::Down);
    assert_eq!(taps.get(), 0);
    assert!(runtime.take_platform_view_commands().is_empty());
    touch(&mut runtime, point, PointerPhase::Up);
    let events: Vec<_> = runtime
        .take_platform_view_commands()
        .into_iter()
        .map(|command| match command {
            PlatformViewCommand::Pointer { id, event } if id == view.id() => {
                (event.phase, event.local_position)
            }
            unexpected => panic!("unexpected event: {unexpected:?}"),
        })
        .collect();
    let local = Offset::new(100., 50.);
    assert_eq!(taps.get(), 0);
    assert_eq!(
        events,
        [(PointerPhase::Down, local), (PointerPhase::Up, local)]
    );
}

fn touch_events(
    runtime: &mut Runtime,
    view: &PlatformViewController,
) -> Vec<(PointerPhase, Offset)> {
    runtime
        .take_platform_view_commands()
        .into_iter()
        .map(|command| match command {
            PlatformViewCommand::Pointer { id, event } if id == view.id() => {
                (event.phase, event.local_position)
            }
            unexpected => panic!("unexpected host command: {unexpected:?}"),
        })
        .collect()
}

fn top_left_platform(view: &PlatformViewController) -> SizedBox {
    SizedBox::new()
        .width(200.)
        .height(100.)
        .child(PlatformViewSurface::new(view.clone()))
}

fn desktop_constraints() -> Constraints {
    Constraints::tight(Size::new(800., 600.))
}

#[test]
fn sole_view_receives_down_and_up_at_its_local_point() {
    use incular_config::Alignment;
    use incular_widgets::Align;

    let view = native_view();
    let scene = Align::new(Alignment::TOP_LEFT, top_left_platform(&view));
    let mut runtime = Runtime::new(scene.into()).unwrap();
    runtime.run_frame(desktop_constraints()).unwrap();
    let _ = runtime.take_platform_view_commands();
    let point = Offset::new(50., 50.);
    touch(&mut runtime, point, PointerPhase::Down);
    assert_eq!(
        touch_events(&mut runtime, &view),
        [(PointerPhase::Down, point)]
    );
    touch(&mut runtime, point, PointerPhase::Up);
    assert_eq!(
        touch_events(&mut runtime, &view),
        [(PointerPhase::Up, point)]
    );
}

#[test]
fn the_platform_view_claims_on_up_when_parent_drag_and_long_press_withdraw() {
    use incular_config::Alignment;
    use incular_widgets::{Align, GestureDetector};
    use std::{cell::Cell, rc::Rc};

    let view = native_view();
    let parent_dragged = Rc::new(Cell::new(false));
    let parent_held = Rc::new(Cell::new(false));
    let parent = GestureDetector::new(top_left_platform(&view))
        .on_vertical_drag_start({
            let parent_dragged = parent_dragged.clone();
            move |_| parent_dragged.set(true)
        })
        .on_long_press({
            let parent_held = parent_held.clone();
            move || parent_held.set(true)
        });
    let mut runtime = Runtime::new(Align::new(Alignment::TOP_LEFT, parent).into()).unwrap();
    runtime.run_frame(desktop_constraints()).unwrap();
    let _ = runtime.take_platform_view_commands();
    let point = Offset::new(50., 50.);
    touch(&mut runtime, point, PointerPhase::Down);
    assert!(runtime.take_platform_view_commands().is_empty());
    touch(&mut runtime, point, PointerPhase::Up);
    assert!(!parent_dragged.get());
    assert!(!parent_held.get());
    assert_eq!(
        touch_events(&mut runtime, &view),
        [(PointerPhase::Down, point), (PointerPhase::Up, point)]
    );
}

#[test]
fn rebuilding_a_view_does_not_drop_its_forwarded_gesture() {
    use incular_config::Alignment;
    use incular_widgets::Align;

    let view = native_view();
    let scene = || -> Widget { Align::new(Alignment::TOP_LEFT, top_left_platform(&view)).into() };
    let mut runtime = Runtime::new(scene()).unwrap();
    runtime.run_frame(desktop_constraints()).unwrap();
    let _ = runtime.take_platform_view_commands();
    let start = Offset::new(50., 50.);
    let outside = Offset::new(50., 150.);
    touch(&mut runtime, start, PointerPhase::Down);
    touch(&mut runtime, outside, PointerPhase::Move);

    assert_eq!(
        touch_events(&mut runtime, &view),
        [(PointerPhase::Down, start), (PointerPhase::Move, outside)]
    );
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, scene()).unwrap();
    runtime.run_frame(desktop_constraints()).unwrap();
    assert!(runtime.take_platform_view_commands().is_empty());
    touch(&mut runtime, outside, PointerPhase::Up);
    assert_eq!(
        touch_events(&mut runtime, &view),
        [(PointerPhase::Up, outside)]
    );
}

fn mount_with_parent(parent: impl Into<Widget>) -> Runtime {
    use incular_config::Alignment;
    use incular_widgets::Align;

    let mut runtime = Runtime::new(Align::new(Alignment::TOP_LEFT, parent).into()).unwrap();
    runtime.run_frame(desktop_constraints()).unwrap();
    let _ = runtime.take_platform_view_commands();
    runtime
}

fn platform_team_slot(
    view: &PlatformViewController,
    factory: impl Into<incular_widgets::ErasedGestureRecognizerFactory>,
) -> SizedBox {
    SizedBox::new()
        .width(200.)
        .height(100.)
        .child(PlatformViewSurface::new(view.clone()).gesture_recognizers([factory]))
}

#[test]
fn platform_drag_recognizer_claims_before_the_parent_drag() {
    use incular_widgets::{
        GestureDetector, GestureRecognizerFactoryWithHandlers, VerticalDragGestureRecognizer,
    };
    use std::{cell::Cell, rc::Rc};

    let view = native_view();
    let factory =
        GestureRecognizerFactoryWithHandlers::<VerticalDragGestureRecognizer>::with_initializer(
            |_| {},
        );
    let parent_claimed = Rc::new(Cell::new(false));
    let parent = GestureDetector::new(platform_team_slot(&view, factory)).on_vertical_drag_start({
        let parent_claimed = parent_claimed.clone();
        move |_| parent_claimed.set(true)
    });
    let mut runtime = mount_with_parent(parent);
    let start = Offset::new(50., 50.);
    let end = Offset::new(50., 150.);
    touch(&mut runtime, start, PointerPhase::Down);
    assert!(runtime.take_platform_view_commands().is_empty());
    touch(&mut runtime, end, PointerPhase::Move);
    assert_eq!(
        touch_events(&mut runtime, &view),
        [(PointerPhase::Down, start), (PointerPhase::Move, end)]
    );
    touch(&mut runtime, end, PointerPhase::Up);
    assert_eq!(touch_events(&mut runtime, &view), [(PointerPhase::Up, end)]);
    assert!(!parent_claimed.get());
}

#[test]
fn platform_long_press_wins_when_both_deadlines_are_due() {
    use incular_core::time::Instant;
    use incular_widgets::ArenaGestureRecognizer;
    use incular_widgets::internal::GestureCallbacks;
    use incular_widgets::{
        GestureDetector, GestureRecognizerFactoryWithHandlers, LongPressGestureRecognizer,
    };
    use std::{cell::Cell, rc::Rc, time::Duration};

    let view = native_view();
    let factory = GestureRecognizerFactoryWithHandlers::new(
        || {
            ArenaGestureRecognizer::new(
                LongPressGestureRecognizer::new(GestureCallbacks::default()),
            )
        },
        |_| {},
    );
    let parent_claimed = Rc::new(Cell::new(false));
    let parent = GestureDetector::new(platform_team_slot(&view, factory)).on_long_press({
        let parent_claimed = parent_claimed.clone();
        move || parent_claimed.set(true)
    });
    let mut runtime = mount_with_parent(parent);
    let point = Offset::new(50., 50.);
    touch(&mut runtime, point, PointerPhase::Down);
    assert!(runtime.take_platform_view_commands().is_empty());
    runtime
        .run_frame_at(
            desktop_constraints(),
            Instant::now() + Duration::from_millis(600),
        )
        .unwrap();
    assert!(
        !parent_claimed.get(),
        "the platform child routes its deadline first"
    );
    assert_eq!(
        touch_events(&mut runtime, &view),
        [(PointerPhase::Down, point)]
    );
    touch(&mut runtime, point, PointerPhase::Up);
    assert_eq!(
        touch_events(&mut runtime, &view),
        [(PointerPhase::Up, point)]
    );
}

#[test]
fn platform_tap_recognizer_hands_the_stream_to_its_captain() {
    use incular_widgets::internal::GestureCallbacks;
    use incular_widgets::{
        GestureDetector, GestureRecognizerFactoryWithHandlers, TapGestureRecognizer,
    };
    use std::{cell::Cell, rc::Rc};

    let view = native_view();
    let child_called = Rc::new(Cell::new(false));
    let factory = GestureRecognizerFactoryWithHandlers::<TapGestureRecognizer>::with_initializer({
        let child_called = child_called.clone();
        move |child| {
            child.set_callbacks(GestureCallbacks {
                on_tap: Some({
                    let child_called = child_called.clone();
                    Rc::new(move || child_called.set(true))
                }),
                ..Default::default()
            })
        }
    });
    let parent_claimed = Rc::new(Cell::new(false));
    let parent = GestureDetector::new(platform_team_slot(&view, factory)).on_tap({
        let parent_claimed = parent_claimed.clone();
        move || parent_claimed.set(true)
    });
    let mut runtime = mount_with_parent(parent);
    let point = Offset::new(50., 50.);
    touch(&mut runtime, point, PointerPhase::Down);
    assert!(runtime.take_platform_view_commands().is_empty());
    touch(&mut runtime, point, PointerPhase::Up);
    assert_eq!(
        touch_events(&mut runtime, &view),
        [(PointerPhase::Down, point), (PointerPhase::Up, point)]
    );
    assert!(!child_called.get());
    assert!(!parent_claimed.get());
}

#[test]
fn eager_platform_recognizer_claims_on_down_with_a_competing_drag() {
    use incular_widgets::{
        EagerGestureRecognizer, GestureDetector, GestureRecognizerFactoryWithHandlers,
    };
    use std::{cell::Cell, rc::Rc};

    let view = native_view();
    let factory = GestureRecognizerFactoryWithHandlers::new(EagerGestureRecognizer::new, |_| {});
    let parent_claimed = Rc::new(Cell::new(false));
    let parent = GestureDetector::new(platform_team_slot(&view, factory)).on_vertical_drag_start({
        let parent_claimed = parent_claimed.clone();
        move |_| parent_claimed.set(true)
    });
    let mut runtime = mount_with_parent(parent);
    let start = Offset::new(50., 50.);
    let end = Offset::new(50., 150.);
    touch(&mut runtime, start, PointerPhase::Down);
    assert_eq!(
        touch_events(&mut runtime, &view),
        [(PointerPhase::Down, start)]
    );
    touch(&mut runtime, end, PointerPhase::Move);
    touch(&mut runtime, end, PointerPhase::Up);
    assert_eq!(
        touch_events(&mut runtime, &view),
        [(PointerPhase::Move, end), (PointerPhase::Up, end)]
    );
    assert!(!parent_claimed.get());
}

#[test]
fn mounted_view_reuses_gesture_factories_when_only_hit_behavior_changes() {
    use incular_widgets::{
        EagerGestureRecognizer, GestureRecognizerFactoryWithHandlers, PlatformViewHitTestBehavior,
    };
    use std::{cell::Cell, rc::Rc};

    let view = native_view();
    let constructions = Rc::new(Cell::new(0));
    let scene = |behavior| -> Widget {
        let factory = GestureRecognizerFactoryWithHandlers::new(
            {
                let constructions = constructions.clone();
                move || {
                    constructions.set(constructions.get() + 1);
                    EagerGestureRecognizer::new()
                }
            },
            |_| {},
        );
        PlatformViewSurface::new(view.clone())
            .gesture_recognizers([factory])
            .hit_test_behavior(behavior)
            .into()
    };

    let mut runtime = Runtime::new(scene(PlatformViewHitTestBehavior::Opaque)).unwrap();
    runtime.run_frame(desktop_constraints()).unwrap();
    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root, scene(PlatformViewHitTestBehavior::Translucent))
        .unwrap();
    runtime.run_frame(desktop_constraints()).unwrap();
    assert_eq!(constructions.get(), 1);
}

#[test]
fn platform_eager_recognizer_respects_both_device_and_button_filters() {
    use incular_widgets::{
        EagerGestureRecognizer, GestureDetector, GestureRecognizerFactoryWithHandlers,
    };
    use std::{cell::Cell, rc::Rc};

    for recognizer in [
        EagerGestureRecognizer::new().supported_devices([PointerDeviceKind::Mouse]),
        EagerGestureRecognizer::new().allowed_buttons_filter(|buttons| buttons == 2),
    ] {
        let view = native_view();
        let factory = GestureRecognizerFactoryWithHandlers::new(move || recognizer.clone(), |_| {});
        let parent_claimed = Rc::new(Cell::new(false));
        let parent = GestureDetector::new(platform_team_slot(&view, factory))
            .on_vertical_drag_start({
                let parent_claimed = parent_claimed.clone();
                move |_| parent_claimed.set(true)
            });
        let mut runtime = mount_with_parent(parent);
        let start = Offset::new(50., 50.);
        let end = Offset::new(50., 150.);
        touch(&mut runtime, start, PointerPhase::Down);
        assert!(runtime.take_platform_view_commands().is_empty());
        touch(&mut runtime, end, PointerPhase::Move);
        touch(&mut runtime, end, PointerPhase::Up);
        assert!(runtime.take_platform_view_commands().is_empty());
        assert!(parent_claimed.get());
    }
}

fn platform_focus_scene(
    child: Option<(&PlatformViewController, &incular_widgets::FocusNode, f32)>,
    sibling: &incular_widgets::FocusNode,
) -> Widget {
    use incular_widgets::{Column, Focus};

    let child = child.map_or_else(
        || Widget::from(SizedBox::shrink()),
        |(view, node, height)| {
            let surface = PlatformViewSurface::new(view.clone()).focus_node(node.clone());
            SizedBox::new()
                .width(200.)
                .height(height)
                .child(surface)
                .into()
        },
    );
    let sibling: Widget = Focus::new(SizedBox::new().width(20.).height(20.))
        .node(sibling.clone())
        .into();
    Column::new([child, sibling]).into()
}

fn embedded_focus_fixture() -> (
    Runtime,
    PlatformViewController,
    incular_widgets::FocusNode,
    incular_widgets::FocusNode,
) {
    use incular_widgets::FocusNode;

    let view = native_view();
    let embedded = FocusNode::new();
    let sibling = FocusNode::new();
    let mut runtime = Runtime::new(platform_focus_scene(
        Some((&view, &embedded, 100.)),
        &sibling,
    ))
    .unwrap();
    runtime.run_frame(desktop_constraints()).unwrap();
    assert!(matches!(
        runtime.take_platform_view_commands().as_slice(),
        [PlatformViewCommand::Create { id, .. }, PlatformViewCommand::Place { .. }] if *id == view.id()
    ));
    sibling.request_focus();
    runtime.run_frame(desktop_constraints()).unwrap();
    assert!(sibling.has_primary_focus());
    assert!(!embedded.has_focus());
    assert!(runtime.take_platform_view_commands().is_empty());
    (runtime, view, embedded, sibling)
}

fn send_view_event(runtime: &mut Runtime, event: incular_platform::PlatformViewHostEvent) {
    use incular_platform::PlatformEvent;

    let _ = runtime.handle_platform_event(PlatformEvent::PlatformView(event));
    runtime.run_frame(desktop_constraints()).unwrap();
}

#[test]
fn native_focus_selects_the_embedded_text_client_then_clears_the_same_view() {
    use incular_platform::{PlatformViewHostEvent, next_platform_view_id};

    let (mut runtime, view, embedded, sibling) = embedded_focus_fixture();
    assert!(!view.is_created());
    let unknown = next_platform_view_id();
    send_view_event(&mut runtime, PlatformViewHostEvent::Created(unknown));
    send_view_event(&mut runtime, PlatformViewHostEvent::Focused(unknown));
    assert!(!view.is_created());
    assert!(sibling.has_primary_focus());

    send_view_event(&mut runtime, PlatformViewHostEvent::Created(view.id()));
    assert!(view.is_created());
    assert!(runtime.take_platform_view_commands().is_empty());

    send_view_event(&mut runtime, PlatformViewHostEvent::Focused(view.id()));
    assert!(embedded.has_primary_focus());
    assert!(!sibling.has_focus());
    assert_eq!(
        runtime.take_platform_view_commands(),
        [PlatformViewCommand::SetTextInputClient { id: view.id() }]
    );
    assert!(runtime.take_text_input_commands().is_empty());
    send_view_event(&mut runtime, PlatformViewHostEvent::Focused(view.id()));
    assert!(runtime.take_platform_view_commands().is_empty());

    sibling.request_focus();
    runtime.run_frame(desktop_constraints()).unwrap();
    assert!(sibling.has_primary_focus());
    assert!(!embedded.has_focus());
    assert_eq!(
        runtime.take_platform_view_commands(),
        [PlatformViewCommand::ClearFocus { id: view.id() }]
    );
}

#[test]
fn platform_focus_can_change_before_creation_but_host_commands_wait() {
    use incular_platform::PlatformViewHostEvent;

    let (mut runtime, view, embedded, sibling) = embedded_focus_fixture();
    send_view_event(&mut runtime, PlatformViewHostEvent::Focused(view.id()));
    assert!(embedded.has_primary_focus());
    assert!(!sibling.has_focus());
    assert!(runtime.take_platform_view_commands().is_empty());

    send_view_event(&mut runtime, PlatformViewHostEvent::Created(view.id()));
    assert!(embedded.has_primary_focus());
    assert!(runtime.take_platform_view_commands().is_empty());
    sibling.request_focus();
    runtime.run_frame(desktop_constraints()).unwrap();
    assert_eq!(
        runtime.take_platform_view_commands(),
        [PlatformViewCommand::ClearFocus { id: view.id() }]
    );

    send_view_event(&mut runtime, PlatformViewHostEvent::Focused(view.id()));
    assert!(embedded.has_primary_focus());
    assert_eq!(
        runtime.take_platform_view_commands(),
        [PlatformViewCommand::SetTextInputClient { id: view.id() }]
    );
}

#[test]
fn late_native_focus_cannot_restore_an_unmounted_view() {
    use incular_platform::PlatformViewHostEvent;

    let (mut runtime, view, embedded, sibling) = embedded_focus_fixture();
    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root, platform_focus_scene(None, &sibling))
        .unwrap();
    runtime.run_frame(desktop_constraints()).unwrap();
    let _ = runtime.take_platform_view_commands();

    send_view_event(&mut runtime, PlatformViewHostEvent::Created(view.id()));
    assert!(
        view.is_created(),
        "a detached but live native view can finish creating"
    );
    send_view_event(&mut runtime, PlatformViewHostEvent::Focused(view.id()));
    assert!(sibling.has_primary_focus());
    assert!(!embedded.has_focus());
    assert!(runtime.take_platform_view_commands().is_empty());
}

#[test]
fn a_creation_acknowledged_during_zero_height_layout_survives_expansion() {
    use incular_platform::PlatformViewHostEvent;

    let (mut runtime, view, embedded, sibling) = embedded_focus_fixture();
    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(
            root,
            platform_focus_scene(Some((&view, &embedded, 0.)), &sibling),
        )
        .unwrap();
    runtime.run_frame(desktop_constraints()).unwrap();
    let _ = runtime.take_platform_view_commands();
    send_view_event(&mut runtime, PlatformViewHostEvent::Created(view.id()));
    assert!(view.is_created());
    assert!(runtime.take_platform_view_commands().is_empty());

    runtime
        .schedule_update(
            root,
            platform_focus_scene(Some((&view, &embedded, 100.)), &sibling),
        )
        .unwrap();
    runtime.run_frame(desktop_constraints()).unwrap();
    let _ = runtime.take_platform_view_commands();
    send_view_event(&mut runtime, PlatformViewHostEvent::Focused(view.id()));
    assert!(embedded.has_primary_focus());
    assert_eq!(
        runtime.take_platform_view_commands(),
        [PlatformViewCommand::SetTextInputClient { id: view.id() }]
    );
}

#[test]
fn embedded_semantics_reserves_a_stable_leaf_before_creation() {
    use incular_accessibility::MobileAccessibilityProjection;
    use incular_config::Alignment;
    use incular_core::Transform;
    use incular_platform::PlatformViewHostEvent;
    use incular_semantics::SemanticsHitTestBehavior;
    use incular_widgets::{Align, Semantics};

    let view = native_view();
    let scene = Semantics::new(Align::new(
        Alignment::BOTTOM_RIGHT,
        SizedBox::new()
            .width(200.)
            .height(100.)
            .child(PlatformViewSurface::new(view.clone())),
    ))
    .container(true);
    let mut runtime = Runtime::new(scene.into()).unwrap();
    runtime.run_frame(desktop_constraints()).unwrap();
    let _ = runtime.take_platform_view_commands();

    let bounds = rect(600., 500., 200., 100.);
    let matching_leaf = |runtime: &Runtime, platform_view_id| {
        let tree = runtime.tree().semantics();
        let root = tree
            .node(tree.root().expect("outer semantic boundary"))
            .unwrap();
        let leaf = root
            .children
            .iter()
            .filter_map(|&id| tree.node(id))
            .find(|node| node.bounds == bounds)
            .expect("embedded platform view must have its own semantic boundary before creation");
        assert!(leaf.state.container);
        assert_eq!(leaf.state.platform_view_id, platform_view_id);
        assert_eq!(
            leaf.state.hit_test_behavior,
            if platform_view_id.is_some() {
                SemanticsHitTestBehavior::Transparent
            } else {
                SemanticsHitTestBehavior::Defer
            }
        );
        assert!(leaf.children.is_empty());
        let element = runtime.tree().element_for_semantic_node(leaf.id).unwrap();
        assert_eq!(
            runtime.tree().element_layout_size(element),
            Some(Size::new(200., 100.))
        );
        let (transform, local_size) = runtime.tree().element_geometry(element).unwrap();
        assert_eq!(transform, Transform::translation(Offset::new(600., 500.)));
        assert_eq!(local_size, Size::new(200., 100.));
        leaf.id
    };
    let before = matching_leaf(&runtime, None);
    let mut projection = MobileAccessibilityProjection::new();
    let first_update = projection.sync(runtime.tree().semantics()).unwrap();
    let native_id = projection.native_node_id(before).unwrap();
    assert!(first_update.nodes.iter().any(|node| {
        node.native_id == native_id && node.semantic.state.platform_view_id.is_none()
    }));
    let layouts = runtime.tree().diagnostics().layouts;
    send_view_event(&mut runtime, PlatformViewHostEvent::Created(view.id()));
    assert_eq!(matching_leaf(&runtime, Some(view.id().0)), before);
    assert_eq!(runtime.tree().diagnostics().layouts, layouts);
    let updated = projection.sync(runtime.tree().semantics()).unwrap();
    assert!(updated.removed.is_empty());
    assert!(updated.nodes.iter().any(|node| {
        node.native_id == native_id && node.semantic.state.platform_view_id == Some(view.id().0)
    }));
    view.dispose();
    runtime.run_frame(desktop_constraints()).unwrap();
    assert_eq!(matching_leaf(&runtime, None), before);
}

#[test]
fn same_platform_recognizer_is_retained_on_rebuild_but_recreated_after_unmount() {
    use incular_config::Alignment;
    use incular_widgets::{Align, EagerGestureRecognizer, GestureRecognizerFactoryWithHandlers};
    use std::{cell::Cell, rc::Rc};

    let view = native_view();
    let constructions = Rc::new(Cell::new(0));
    let surface = || -> Widget {
        let count = constructions.clone();
        let factory = GestureRecognizerFactoryWithHandlers::new(
            move || {
                count.set(count.get() + 1);
                EagerGestureRecognizer::new()
            },
            |_| {},
        );
        platform_team_slot(&view, factory).into()
    };
    let scene = |child: Widget| -> Widget { Align::new(Alignment::TOP_LEFT, child).into() };
    let mut runtime = Runtime::new(scene(surface())).unwrap();
    runtime.run_frame(desktop_constraints()).unwrap();
    let _ = runtime.take_platform_view_commands();
    let root = runtime.tree().root().unwrap();
    assert_eq!(constructions.get(), 1);

    runtime.schedule_update(root, scene(surface())).unwrap();
    runtime.run_frame(desktop_constraints()).unwrap();
    assert_eq!(constructions.get(), 1);
    assert!(runtime.take_platform_view_commands().is_empty());

    runtime
        .schedule_update(root, scene(SizedBox::shrink().into()))
        .unwrap();
    runtime.run_frame(desktop_constraints()).unwrap();
    assert_eq!(constructions.get(), 1);
    assert_eq!(
        runtime.take_platform_view_commands(),
        [place(&view, rect(0., 0., 200., 100.), false)]
    );

    runtime.schedule_update(root, scene(surface())).unwrap();
    runtime.run_frame(desktop_constraints()).unwrap();
    assert_eq!(constructions.get(), 2);
    assert_eq!(
        runtime.take_platform_view_commands(),
        [place(&view, rect(0., 0., 200., 100.), true)]
    );
    let point = Offset::new(50., 50.);
    touch(&mut runtime, point, PointerPhase::Down);
    touch(&mut runtime, point, PointerPhase::Up);
    assert_eq!(
        touch_events(&mut runtime, &view),
        [(PointerPhase::Down, point), (PointerPhase::Up, point)]
    );
}

#[test]
fn a_recreated_native_view_accepts_the_same_factory_type_with_a_fresh_id() {
    use incular_config::Alignment;
    use incular_widgets::{Align, EagerGestureRecognizer, GestureRecognizerFactoryWithHandlers};

    let first = native_view();
    let second = native_view();
    let surface = |controller: &PlatformViewController| -> Widget {
        let factory =
            GestureRecognizerFactoryWithHandlers::new(EagerGestureRecognizer::new, |_| {});
        platform_team_slot(controller, factory).into()
    };
    let scene = |child: Widget| -> Widget { Align::new(Alignment::TOP_LEFT, child).into() };
    let mut runtime = Runtime::new(scene(surface(&first))).unwrap();
    runtime.run_frame(desktop_constraints()).unwrap();
    let _ = runtime.take_platform_view_commands();
    let root = runtime.tree().root().unwrap();
    first.dispose();
    runtime
        .schedule_update(root, scene(SizedBox::shrink().into()))
        .unwrap();
    runtime.run_frame(desktop_constraints()).unwrap();
    assert_eq!(
        runtime.take_platform_view_commands(),
        [PlatformViewCommand::Dispose { id: first.id() }]
    );
    runtime
        .schedule_update(root, scene(surface(&second)))
        .unwrap();
    runtime.run_frame(desktop_constraints()).unwrap();
    assert!(matches!(
        runtime.take_platform_view_commands().as_slice(),
        [PlatformViewCommand::Create { id, .. }, PlatformViewCommand::Place { .. }] if *id == second.id()
    ));
    assert_ne!(first.id(), second.id());
    let point = Offset::new(50., 50.);
    touch(&mut runtime, point, PointerPhase::Down);
    touch(&mut runtime, point, PointerPhase::Up);
    assert_eq!(
        touch_events(&mut runtime, &second),
        [(PointerPhase::Down, point), (PointerPhase::Up, point)]
    );
}

fn android_view_slot(view: incular_widgets::AndroidView) -> Widget {
    SizedBox::new().width(200.).height(100.).child(view).into()
}

fn host_creation(
    commands: &[PlatformViewCommand],
) -> (
    incular_platform::PlatformViewId,
    &str,
    &[u8],
    TextDirection,
    Rect,
) {
    match commands {
        [
            PlatformViewCommand::Create {
                id,
                view_type,
                creation_params,
                layout_direction,
                ..
            },
            PlatformViewCommand::Place {
                id: placed,
                bounds,
                visible: true,
                ..
            },
        ] if id == placed => (*id, view_type, creation_params, *layout_direction, *bounds),
        unexpected => panic!("expected one creation and its initial placement: {unexpected:?}"),
    }
}

#[test]
fn android_view_owns_creation_and_preserves_encoded_parameters() {
    use incular_config::Alignment;
    use incular_platform::PlatformViewHostEvent;
    use incular_widgets::{Align, AndroidView};
    use std::{cell::RefCell, rc::Rc};

    for parameters in [b"".as_slice(), b"creation parameters".as_slice()] {
        let created = Rc::new(RefCell::new(Vec::new()));
        let view = AndroidView::new("webview")
            .layout_direction(TextDirection::Ltr)
            .creation_params(parameters)
            .on_platform_view_created({
                let created = created.clone();
                move |id| created.borrow_mut().push(id)
            });
        let tree = Align::new(Alignment::CENTER, android_view_slot(view));
        let mut runtime = Runtime::new(tree.into()).unwrap();
        runtime.run_frame(desktop_constraints()).unwrap();
        let commands = runtime.take_platform_view_commands();
        let (id, kind, payload, direction, bounds) = host_creation(&commands);
        assert_eq!(
            (kind, payload, direction, bounds),
            (
                "webview",
                parameters,
                TextDirection::Ltr,
                rect(300., 250., 200., 100.)
            )
        );
        assert!(created.borrow().is_empty());
        for _ in 0..2 {
            send_view_event(&mut runtime, PlatformViewHostEvent::Created(id));
        }
        assert_eq!(*created.borrow(), [id]);
        assert!(runtime.take_platform_view_commands().is_empty());
    }
}

#[test]
fn android_view_replaces_its_platform_type_and_disposes_automatically() {
    use incular_config::Alignment;
    use incular_platform::PlatformViewHostEvent;
    use incular_widgets::{Align, AndroidView};

    let scene = |kind: Option<&str>| -> Widget {
        Align::new(
            Alignment::CENTER,
            kind.map_or_else(
                || Widget::from(SizedBox::new().width(200.).height(100.)),
                |kind| {
                    android_view_slot(AndroidView::new(kind).layout_direction(TextDirection::Ltr))
                },
            ),
        )
        .into()
    };
    let mut runtime = Runtime::new(scene(Some("webview"))).unwrap();
    runtime.run_frame(desktop_constraints()).unwrap();
    let first = host_creation(&runtime.take_platform_view_commands()).0;
    let root = runtime.tree().root().unwrap();

    runtime
        .schedule_update(root, scene(Some("webview")))
        .unwrap();
    runtime.run_frame(desktop_constraints()).unwrap();
    assert!(runtime.take_platform_view_commands().is_empty());

    runtime.schedule_update(root, scene(Some("maps"))).unwrap();
    runtime.run_frame(desktop_constraints()).unwrap();
    let changed = runtime.take_platform_view_commands();
    let Some((PlatformViewCommand::Dispose { id: old }, created)) = changed.split_last() else {
        panic!("old view was not disposed: {changed:?}");
    };
    let (second, kind, _, direction, bounds) = host_creation(created);
    assert_eq!(*old, first);
    assert_ne!(first, second);
    assert_eq!(
        (kind, direction, bounds),
        ("maps", TextDirection::Ltr, rect(300., 250., 200., 100.))
    );

    runtime.schedule_update(root, scene(None)).unwrap();
    runtime.run_frame(desktop_constraints()).unwrap();
    assert_eq!(
        runtime.take_platform_view_commands(),
        [PlatformViewCommand::Dispose { id: second }]
    );
    send_view_event(&mut runtime, PlatformViewHostEvent::Created(second));
    send_view_event(&mut runtime, PlatformViewHostEvent::Focused(second));
    assert!(runtime.take_platform_view_commands().is_empty());
}

#[test]
fn android_view_reports_both_axes_of_its_asymmetric_padding_offset() {
    use incular_widgets::AndroidView;

    let mut runtime = Runtime::new(
        Padding::new(
            EdgeInsets::from_ltrb(10., 20., 0., 0.),
            AndroidView::new("webview").layout_direction(TextDirection::Ltr),
        )
        .into(),
    )
    .unwrap();
    runtime.run_frame(desktop_constraints()).unwrap();
    let commands = runtime.take_platform_view_commands();
    assert_eq!(host_creation(&commands).4, rect(10., 20., 790., 580.));
    runtime.run_frame(desktop_constraints()).unwrap();
    assert!(runtime.take_platform_view_commands().is_empty());
}

#[test]
fn android_view_updates_resolved_direction_without_recreating_the_id() {
    use incular_config::Alignment;
    use incular_widgets::{Align, AndroidView, Directionality};

    for inherited in [false, true] {
        let scene = |direction| -> Widget {
            let view = AndroidView::new("maps");
            if inherited {
                Directionality::new(
                    direction,
                    Align::new(Alignment::CENTER, android_view_slot(view)),
                )
                .into()
            } else {
                Align::new(
                    Alignment::CENTER,
                    android_view_slot(view.layout_direction(direction)),
                )
                .into()
            }
        };
        let mut runtime = Runtime::new(scene(TextDirection::Rtl)).unwrap();
        runtime.run_frame(desktop_constraints()).unwrap();
        let commands = runtime.take_platform_view_commands();
        let (id, kind, _, direction, bounds) = host_creation(&commands);
        assert_eq!(
            (kind, direction, bounds),
            ("maps", TextDirection::Rtl, rect(300., 250., 200., 100.))
        );
        let root = runtime.tree().root().unwrap();
        runtime
            .schedule_update(root, scene(TextDirection::Ltr))
            .unwrap();
        runtime.run_frame(desktop_constraints()).unwrap();
        assert_eq!(
            runtime.take_platform_view_commands(),
            [PlatformViewCommand::SetDirection {
                id,
                direction: TextDirection::Ltr
            }]
        );
    }
}

#[test]
fn platform_view_link_replaces_a_noninteractive_placeholder_only_after_creation() {
    use incular_config::Alignment;
    use incular_platform::PlatformViewHostEvent;
    use incular_widgets::{Align, PlatformViewLink};
    use std::{cell::Cell, rc::Rc};

    let factories = Rc::new(Cell::new(0));
    let link = PlatformViewLink::new(
        "webview",
        |params| params.create_controller(Vec::new(), TextDirection::Ltr),
        {
            let factories = factories.clone();
            move |_, controller| {
                factories.set(factories.get() + 1);
                PlatformViewSurface::new(controller).into()
            }
        },
    );
    let scene = |height: f32| -> Widget {
        Align::new(
            Alignment::CENTER,
            SizedBox::new()
                .width(200.)
                .height(height)
                .child(link.clone()),
        )
        .into()
    };
    let mut runtime = Runtime::new(scene(0.)).unwrap();
    runtime.run_frame(desktop_constraints()).unwrap();
    assert!(runtime.take_platform_view_commands().is_empty());
    assert_eq!(factories.get(), 0);
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, scene(100.)).unwrap();
    runtime.run_frame(desktop_constraints()).unwrap();
    let commands = runtime.take_platform_view_commands();
    let (id, _, _, _, bounds) = host_creation(&commands);
    assert_eq!(bounds, rect(300., 250., 200., 100.));
    let point = Offset::new(350., 275.);
    assert!(!runtime.tree().hit_test_contains_platform_view(point));
    touch(&mut runtime, point, PointerPhase::Down);
    touch(&mut runtime, point, PointerPhase::Up);
    assert!(runtime.take_platform_view_commands().is_empty());
    assert_eq!(factories.get(), 0);

    send_view_event(&mut runtime, PlatformViewHostEvent::Created(id));
    assert_eq!(factories.get(), 1);
    assert!(runtime.tree().hit_test_contains_platform_view(point));
    assert!(runtime.take_platform_view_commands().is_empty());
    runtime.schedule_update(root, scene(100.)).unwrap();
    runtime.run_frame(desktop_constraints()).unwrap();
    assert_eq!(factories.get(), 1);
    assert!(runtime.take_platform_view_commands().is_empty());

    runtime
        .schedule_update(
            root,
            Align::new(Alignment::CENTER, SizedBox::shrink()).into(),
        )
        .unwrap();
    runtime.run_frame(desktop_constraints()).unwrap();
    assert_eq!(
        runtime.take_platform_view_commands(),
        [PlatformViewCommand::Dispose { id }]
    );
}

#[test]
fn pending_platform_view_link_disposes_once_and_ignores_late_callbacks() {
    use incular_config::Alignment;
    use incular_platform::PlatformViewHostEvent;
    use incular_widgets::{Align, PlatformViewCreationParams, PlatformViewLink};
    use std::{cell::RefCell, rc::Rc};

    let params = Rc::new(RefCell::new(None::<PlatformViewCreationParams>));
    let link = PlatformViewLink::new(
        "webview",
        {
            let pending = params.clone();
            move |params| {
                let controller = params.create_controller(Vec::new(), TextDirection::Ltr);
                assert!(controller.awaiting_creation());
                *pending.borrow_mut() = Some(params);
                controller
            }
        },
        |_, _| panic!("a removed link must not build its late surface"),
    );
    let mut runtime = Runtime::new(Align::new(Alignment::CENTER, link).into()).unwrap();
    runtime.run_frame(desktop_constraints()).unwrap();
    let id = host_creation(&runtime.take_platform_view_commands()).0;
    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(
            root,
            Align::new(Alignment::CENTER, SizedBox::shrink()).into(),
        )
        .unwrap();
    runtime.run_frame(desktop_constraints()).unwrap();
    assert_eq!(
        runtime.take_platform_view_commands(),
        [PlatformViewCommand::Dispose { id }]
    );

    let saved = params.borrow().as_ref().unwrap().clone();
    saved.on_platform_view_created(id);
    saved.on_focus_changed(true);
    send_view_event(&mut runtime, PlatformViewHostEvent::Created(id));
    assert!(runtime.take_platform_view_commands().is_empty());
}

#[test]
fn platform_view_link_keeps_same_type_across_rebuild_and_replaces_type_with_custom_surface() {
    use incular_config::Alignment;
    use incular_widgets::{Align, GlobalKey, PlatformViewLink, Semantics};
    use std::{cell::RefCell, rc::Rc};

    let key = GlobalKey::new();
    let ids = Rc::new(RefCell::new(Vec::new()));
    let surfaces = Rc::new(RefCell::new(Vec::new()));
    let scene = |kind: &str| -> Widget {
        let link = PlatformViewLink::new(
            kind,
            {
                let ids = ids.clone();
                move |params| {
                    ids.borrow_mut().push((params.id, params.view_type.clone()));
                    let controller = params.create_controller(Vec::new(), TextDirection::Ltr);
                    params.on_platform_view_created(params.id);
                    controller
                }
            },
            {
                let surfaces = surfaces.clone();
                move |_, controller| {
                    surfaces.borrow_mut().push(controller.id());
                    Semantics::new(SizedBox::expand())
                        .label("custom presentation")
                        .into()
                }
            },
        );
        Align::new(
            Alignment::CENTER,
            SizedBox::new()
                .width(200.)
                .height(100.)
                .child(Widget::from(link).with_key(key)),
        )
        .into()
    };
    let mut runtime = Runtime::new(scene("webview")).unwrap();
    runtime.run_frame(desktop_constraints()).unwrap();
    let first = host_creation(&runtime.take_platform_view_commands()).0;
    let point = Offset::new(400., 300.);
    assert!(!runtime.tree().hit_test_contains_platform_view(point));
    assert!(
        runtime
            .tree()
            .semantics()
            .iter()
            .any(|(_, node)| { node.label.as_deref() == Some("custom presentation") })
    );
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, scene("webview")).unwrap();
    runtime.run_frame(desktop_constraints()).unwrap();
    assert!(runtime.take_platform_view_commands().is_empty());
    assert_eq!(surfaces.borrow().as_slice(), [first]);

    runtime.schedule_update(root, scene("maps")).unwrap();
    runtime.run_frame(desktop_constraints()).unwrap();
    let updated = runtime.take_platform_view_commands();
    let Some((PlatformViewCommand::Dispose { id: old }, created)) = updated.split_last() else {
        panic!("old controller was not disposed: {updated:?}");
    };
    let second = host_creation(created).0;
    assert_eq!(*old, first);
    assert_ne!(first, second);
    assert_eq!(
        ids.borrow().as_slice(),
        [(first, "webview".into()), (second, "maps".into())]
    );
    assert_eq!(surfaces.borrow().as_slice(), [first, second]);
    assert!(!runtime.tree().hit_test_contains_platform_view(point));
}

#[test]
fn platform_view_link_focus_binds_the_host_client_then_clears_it_on_framework_loss() {
    use incular_platform::PlatformViewHostEvent;
    use incular_widgets::{
        Column, Focus, FocusNode, PlatformViewCreationParams, PlatformViewLink, SequentialFocusHost,
    };
    use std::{cell::RefCell, rc::Rc};

    let pending = Rc::new(RefCell::new(None::<PlatformViewCreationParams>));
    let link = PlatformViewLink::new(
        "webview",
        {
            let pending = pending.clone();
            move |params| {
                let controller = params.create_controller(Vec::new(), TextDirection::Ltr);
                *pending.borrow_mut() = Some(params);
                controller
            }
        },
        |_, controller| PlatformViewSurface::new(controller).into(),
    );
    let surface: Widget = SizedBox::new().width(300.).height(300.).child(link).into();
    let sibling = FocusNode::new();
    let neighbor: Widget = Focus::new(SizedBox::new().width(20.).height(20.))
        .node(sibling.clone())
        .into();
    let mut runtime = Runtime::new(Column::new([surface, neighbor]).into()).unwrap();
    runtime.run_frame(desktop_constraints()).unwrap();
    let id = host_creation(&runtime.take_platform_view_commands()).0;
    send_view_event(&mut runtime, PlatformViewHostEvent::Created(id));
    sibling.request_focus();
    runtime.run_frame(desktop_constraints()).unwrap();
    assert!(sibling.has_primary_focus());
    assert!(runtime.take_platform_view_commands().is_empty());

    let params = pending.borrow().as_ref().unwrap().clone();
    params.on_focus_changed(true);
    runtime.run_frame(desktop_constraints()).unwrap();
    assert!(!sibling.has_focus());
    assert_eq!(
        runtime.take_platform_view_commands(),
        [PlatformViewCommand::SetTextInputClient { id }]
    );
    sibling.request_focus();
    runtime.run_frame(desktop_constraints()).unwrap();
    assert!(sibling.has_primary_focus());
    assert_eq!(
        runtime.take_platform_view_commands(),
        [
            PlatformViewCommand::ClearFocus { id },
            PlatformViewCommand::SetTextInputClient { id },
        ]
    );

    assert!(runtime.traverse_sequential_focus(true));
    runtime.run_frame(desktop_constraints()).unwrap();
    assert!(!sibling.has_focus());
    assert_eq!(
        runtime.take_platform_view_commands(),
        [PlatformViewCommand::SetTextInputClient { id }]
    );
}

#[test]
fn a_link_which_has_presented_its_first_view_builds_replacements_before_the_next_ack() {
    use incular_config::Alignment;
    use incular_platform::PlatformViewHostEvent;
    use incular_widgets::{Align, PlatformViewCreationParams, PlatformViewLink};
    use std::{cell::RefCell, rc::Rc};

    let built = Rc::new(RefCell::new(Vec::new()));
    let callbacks = Rc::new(RefCell::new(Vec::<PlatformViewCreationParams>::new()));
    let scene = |kind: &str| -> Widget {
        let built = built.clone();
        let link = PlatformViewLink::new(
            kind,
            {
                let callbacks = callbacks.clone();
                move |params| {
                    let controller = params.create_controller(Vec::new(), TextDirection::Ltr);
                    callbacks.borrow_mut().push(params);
                    controller
                }
            },
            move |_, controller| {
                built.borrow_mut().push(controller.id());
                PlatformViewSurface::new(controller).into()
            },
        );
        Align::new(
            Alignment::CENTER,
            SizedBox::new().width(200.).height(100.).child(link),
        )
        .into()
    };
    let mut runtime = Runtime::new(scene("webview")).unwrap();
    runtime.run_frame(desktop_constraints()).unwrap();
    let first = host_creation(&runtime.take_platform_view_commands()).0;
    assert!(built.borrow().is_empty());
    send_view_event(&mut runtime, PlatformViewHostEvent::Created(first));
    assert_eq!(built.borrow().as_slice(), [first]);

    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, scene("maps")).unwrap();
    runtime.run_frame(desktop_constraints()).unwrap();
    let commands = runtime.take_platform_view_commands();
    let Some((PlatformViewCommand::Dispose { id }, created)) = commands.split_last() else {
        panic!("expected replacement and disposal: {commands:?}");
    };
    let second = host_creation(created).0;
    assert_eq!(*id, first);
    assert_eq!(built.borrow().as_slice(), [first, second]);
    let replacement = callbacks.borrow().last().unwrap().clone();
    replacement.on_platform_view_created(second);
    assert!(
        runtime.frame_requested(),
        "the explicit acknowledgement wakes the retained frame"
    );
    runtime.run_frame(desktop_constraints()).unwrap();
    assert_eq!(built.borrow().as_slice(), [first, second]);
    assert!(
        runtime
            .tree()
            .semantics()
            .iter()
            .any(|(_, node)| { node.state.platform_view_id == Some(second.0) })
    );
    assert!(runtime.take_platform_view_commands().is_empty());
}

#[test]
fn the_pending_link_creation_carries_local_size_and_its_window_offset() {
    use incular_config::Alignment;
    use incular_platform::PlatformViewHostEvent;
    use incular_widgets::{Align, PlatformViewLink};
    use std::{cell::RefCell, rc::Rc};

    let controller = Rc::new(RefCell::new(None::<PlatformViewController>));
    let link = PlatformViewLink::new(
        "webview",
        {
            let controller = controller.clone();
            move |params| {
                let view = params.create_controller(Vec::new(), TextDirection::Ltr);
                assert!(view.awaiting_creation());
                *controller.borrow_mut() = Some(view.clone());
                view
            }
        },
        |_, controller| PlatformViewSurface::new(controller).into(),
    );
    let layout = Constraints::tight(Size::new(400., 200.));
    let mut runtime = Runtime::new(
        Align::new(
            Alignment::CENTER,
            SizedBox::new().width(100.).height(50.).child(link),
        )
        .into(),
    )
    .unwrap();
    runtime.run_frame(layout).unwrap();
    let commands = runtime.take_platform_view_commands();
    let (id, _, _, _, placement) = host_creation(&commands);
    assert_eq!(placement, rect(150., 75., 100., 50.));
    assert!(matches!(
        commands[0],
        PlatformViewCommand::Create { initial_layout: Some(bounds), .. }
            if bounds == rect(150., 75., 100., 50.)
    ));
    let handle = controller.borrow().as_ref().unwrap().clone();
    assert!(!handle.awaiting_creation());
    assert!(!handle.is_created());
    let _ = runtime.handle_platform_event(incular_platform::PlatformEvent::PlatformView(
        PlatformViewHostEvent::Created(id),
    ));
    runtime.run_frame(layout).unwrap();
    assert!(handle.is_created());
    assert!(runtime.take_platform_view_commands().is_empty());
}

#[test]
fn a_link_can_issue_layoutless_creation_once_even_in_a_zero_size_slot() {
    use incular_config::Alignment;
    use incular_platform::PlatformViewHostEvent;
    use incular_widgets::{Align, PlatformViewLink};

    for initial_height in [0., 100.] {
        let link = PlatformViewLink::new(
            "webview",
            |params| {
                let controller = params.create_controller(Vec::new(), TextDirection::Ltr);
                assert!(controller.create_without_layout());
                assert!(!controller.awaiting_creation());
                assert!(!controller.create_without_layout());
                controller
            },
            |_, controller| PlatformViewSurface::new(controller).into(),
        );
        let scene = |height: f32| -> Widget {
            Align::new(
                Alignment::CENTER,
                SizedBox::new()
                    .width(200.)
                    .height(height)
                    .child(link.clone()),
            )
            .into()
        };
        let mut runtime = Runtime::new(scene(initial_height)).unwrap();
        runtime.run_frame(desktop_constraints()).unwrap();
        let commands = runtime.take_platform_view_commands();
        let [
            PlatformViewCommand::Create {
                id,
                initial_layout: None,
                ..
            },
            rest @ ..,
        ] = commands.as_slice()
        else {
            panic!("expected one independent Create and optional Place: {commands:?}");
        };
        if initial_height == 0. {
            assert!(rest.is_empty());
        } else {
            assert_eq!(
                rest,
                [PlatformViewCommand::Place {
                    id: *id,
                    bounds: rect(300., 250., 200., 100.),
                    visible_bounds: rect(300., 250., 200., 100.),
                    visible: true
                }]
            );
        }
        send_view_event(&mut runtime, PlatformViewHostEvent::Created(*id));
        assert!(runtime.take_platform_view_commands().is_empty());

        let root = runtime.tree().root().unwrap();
        runtime.schedule_update(root, scene(100.)).unwrap();
        runtime.run_frame(desktop_constraints()).unwrap();
        let commands = runtime.take_platform_view_commands();
        if initial_height == 0. {
            assert!(
                matches!(commands.as_slice(), [PlatformViewCommand::Place {id: placed, ..}] if placed == id)
            );
        } else {
            assert!(commands.is_empty());
        }
    }
}

#[test]
fn unacknowledged_link_placeholders_can_be_evicted_by_a_long_lazy_list_jump() {
    use incular_widgets::{Directionality, ListView, PlatformViewLink, ScrollController};
    use std::collections::HashSet;

    let scroll = ScrollController::new();
    let list = ListView::builder(200, |_| -> Widget {
        SizedBox::new()
            .height(100.)
            .child(PlatformViewLink::new(
                "webview",
                |params| params.create_controller(Vec::new(), TextDirection::Ltr),
                |_, _| panic!("these controllers never receive a creation acknowledgement"),
            ))
            .into()
    })
    .controller(scroll.clone());
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, list).into()).unwrap();
    runtime.run_frame(desktop_constraints()).unwrap();
    let initial: HashSet<_> = runtime
        .take_platform_view_commands()
        .into_iter()
        .filter_map(|command| match command {
            PlatformViewCommand::Create { id, .. } => Some(id),
            _ => None,
        })
        .collect();
    assert!(!initial.is_empty());
    scroll.jump_to(5000.);
    runtime.run_frame(desktop_constraints()).unwrap();
    let after = runtime.take_platform_view_commands();
    assert!(after.iter().any(|command| {
        matches!(command, PlatformViewCommand::Dispose { id } if initial.contains(id))
    }));
    assert!(after.iter().any(|command| {
        matches!(command, PlatformViewCommand::Create { id, .. } if !initial.contains(id))
    }));
}

#[test]
fn keyed_android_view_keeps_its_id_when_rebuilt_in_the_same_location() {
    use incular_config::Alignment;
    use incular_widgets::{Align, AndroidView, GlobalKey};

    let key = GlobalKey::new();
    let scene = || -> Widget {
        let view = Widget::from(AndroidView::new("webview").layout_direction(TextDirection::Ltr))
            .with_key(key);
        Align::new(
            Alignment::CENTER,
            SizedBox::new().width(200.).height(100.).child(view),
        )
        .into()
    };
    let mut runtime = Runtime::new(scene()).unwrap();
    runtime.run_frame(desktop_constraints()).unwrap();
    let id = host_creation(&runtime.take_platform_view_commands()).0;
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, scene()).unwrap();
    runtime.run_frame(desktop_constraints()).unwrap();
    assert!(runtime.take_platform_view_commands().is_empty());
    assert_eq!(
        runtime.tree().platform_view_placements()[0].controller.id(),
        id
    );
}

#[test]
fn android_focus_failures_report_the_operation_and_missing_plugins_are_ignored() {
    use incular_platform::{
        PlatformOperationError, PlatformOperationErrorKind, PlatformViewFocusError,
        PlatformViewFocusOperation, PlatformViewHostEvent,
    };
    use incular_widgets::AndroidView;
    use std::{cell::RefCell, rc::Rc};

    let mut runtime = Runtime::new(
        AndroidView::new("webview")
            .layout_direction(TextDirection::Ltr)
            .into(),
    )
    .unwrap();
    let reports = Rc::new(RefCell::new(Vec::<PlatformViewFocusError>::new()));
    runtime.observe_platform_view_focus_error({
        let reports = reports.clone();
        move |report| reports.borrow_mut().push(report.clone())
    });
    runtime.run_frame(desktop_constraints()).unwrap();
    let id = host_creation(&runtime.take_platform_view_commands()).0;
    send_view_event(&mut runtime, PlatformViewHostEvent::Created(id));
    let focus = runtime.tree().platform_view_placements()[0]
        .focus_node
        .clone()
        .unwrap();

    focus.request_focus();
    runtime.run_frame(desktop_constraints()).unwrap();
    assert!(focus.has_primary_focus());
    assert_eq!(
        runtime.take_platform_view_commands(),
        [PlatformViewCommand::SetTextInputClient { id }]
    );
    let operation = PlatformViewFocusOperation::SetTextInputClient;
    let error = PlatformOperationError::with_context(
        PlatformOperationErrorKind::NativeFailure,
        "setPlatformViewClient failed",
    );
    send_view_event(
        &mut runtime,
        PlatformViewHostEvent::FocusFailed {
            id,
            operation,
            error: error.clone(),
        },
    );
    assert_eq!(
        reports.borrow().as_slice(),
        [PlatformViewFocusError {
            id,
            operation,
            error,
            context: "while setting the platform view client",
        }]
    );

    focus.unfocus();
    runtime.run_frame(desktop_constraints()).unwrap();
    assert!(!focus.has_primary_focus());
    assert_eq!(
        runtime.take_platform_view_commands(),
        [PlatformViewCommand::ClearFocus { id }]
    );
    let operation = PlatformViewFocusOperation::ClearFocus;
    let error = PlatformOperationError::with_context(
        PlatformOperationErrorKind::NativeFailure,
        "clearFocus failed",
    );
    send_view_event(
        &mut runtime,
        PlatformViewHostEvent::FocusFailed {
            id,
            operation,
            error: error.clone(),
        },
    );
    assert_eq!(reports.borrow().len(), 2);
    assert_eq!(
        reports.borrow()[1],
        PlatformViewFocusError {
            id,
            operation,
            error,
            context: "while clearing the platform view focus",
        }
    );

    for operation in [
        PlatformViewFocusOperation::ClearFocus,
        PlatformViewFocusOperation::SetTextInputClient,
    ] {
        send_view_event(
            &mut runtime,
            PlatformViewHostEvent::FocusFailed {
                id,
                operation,
                error: PlatformOperationError::unsupported(),
            },
        );
    }
    assert_eq!(reports.borrow().len(), 2);
    assert!(runtime.take_platform_view_commands().is_empty());
}

#[test]
fn platform_view_link_reports_a_failed_client_selection_in_link_context() {
    use incular_platform::{
        PlatformOperationError, PlatformOperationErrorKind, PlatformViewFocusError,
        PlatformViewFocusOperation, PlatformViewHostEvent,
    };
    use incular_widgets::PlatformViewLink;
    use std::{cell::RefCell, rc::Rc};

    let link = PlatformViewLink::new(
        "test",
        |params| {
            let controller = params.create_controller(Vec::new(), TextDirection::Ltr);
            params.on_platform_view_created(params.id);
            controller
        },
        |_, controller| PlatformViewSurface::new(controller).into(),
    );
    let mut runtime = Runtime::new(link.into()).unwrap();
    let reports = Rc::new(RefCell::new(Vec::<PlatformViewFocusError>::new()));
    runtime.observe_platform_view_focus_error({
        let reports = reports.clone();
        move |report| reports.borrow_mut().push(report.clone())
    });
    runtime.run_frame(desktop_constraints()).unwrap();
    let id = host_creation(&runtime.take_platform_view_commands()).0;
    let node = runtime.tree().platform_view_placements()[0]
        .focus_node
        .clone()
        .unwrap();
    assert!(!node.has_focus());
    node.request_focus();
    runtime.run_frame(desktop_constraints()).unwrap();
    assert!(node.has_primary_focus());
    assert_eq!(
        runtime.take_platform_view_commands(),
        [PlatformViewCommand::SetTextInputClient { id }]
    );

    let operation = PlatformViewFocusOperation::SetTextInputClient;
    let error = PlatformOperationError::with_context(
        PlatformOperationErrorKind::NativeFailure,
        "Channel failed",
    );
    send_view_event(
        &mut runtime,
        PlatformViewHostEvent::FocusFailed {
            id,
            operation,
            error: error.clone(),
        },
    );
    assert_eq!(
        reports.borrow().as_slice(),
        [PlatformViewFocusError {
            id,
            operation,
            error,
            context: "while handling framework focus changed on platform view",
        }]
    );
}

#[test]
fn platform_controller_callbacks_are_ordered_cancellable_and_removed_on_dispose() {
    use incular_platform::PlatformViewHostEvent;
    use incular_widgets::{Column, FocusNode};
    use std::{cell::RefCell, rc::Rc};

    let views = [native_view(), native_view(), native_view()];
    let nodes = [FocusNode::new(), FocusNode::new(), FocusNode::new()];
    let observed = Rc::new(RefCell::new(Vec::new()));
    for view in &views {
        let seen = observed.clone();
        assert!(
            view.add_on_platform_view_created_listener(move |id| {
                seen.borrow_mut().push(id);
            })
            .is_some()
        );
    }
    let removed = views[0]
        .add_on_platform_view_created_listener(|_| {
            panic!("removed listener cannot observe creation");
        })
        .unwrap();
    assert!(views[0].remove_on_platform_view_created_listener(removed));
    assert!(!views[0].remove_on_platform_view_created_listener(removed));

    let scene = Column::new(views.iter().zip(&nodes).map(|(view, node)| {
        SizedBox::new()
            .width(200.)
            .height(100.)
            .child(PlatformViewSurface::new(view.clone()).focus_node(node.clone()))
    }));
    let mut runtime = Runtime::new(scene.into()).unwrap();
    runtime.run_frame(desktop_constraints()).unwrap();
    assert_eq!(
        runtime
            .take_platform_view_commands()
            .iter()
            .filter(|cmd| matches!(cmd, PlatformViewCommand::Create { .. }))
            .count(),
        3
    );
    assert!(observed.borrow().is_empty());
    for idx in [0, 1, 0] {
        send_view_event(
            &mut runtime,
            PlatformViewHostEvent::Created(views[idx].id()),
        );
    }
    assert_eq!(observed.borrow().as_slice(), [views[0].id(), views[1].id()]);
    assert!(
        views[0]
            .add_on_platform_view_created_listener(|_| panic!("ack does not replay"))
            .is_none()
    );

    send_view_event(&mut runtime, PlatformViewHostEvent::Focused(views[0].id()));
    assert!(nodes[0].has_primary_focus());
    let _ = runtime.take_platform_view_commands();
    views[2].dispose();
    views[2].dispose();
    assert_eq!(
        runtime.take_platform_view_commands(),
        [PlatformViewCommand::Dispose { id: views[2].id() }],
    );
    send_view_event(&mut runtime, PlatformViewHostEvent::Created(views[2].id()));
    send_view_event(&mut runtime, PlatformViewHostEvent::Focused(views[2].id()));
    assert!(views[0].is_created() && views[1].is_created());
    assert!(views[2].is_disposed() && !views[2].is_created());
    assert!(nodes[0].has_primary_focus());
    assert!(!nodes[2].has_focus());
    assert_eq!(observed.borrow().as_slice(), [views[0].id(), views[1].id()]);
    assert!(runtime.take_platform_view_commands().is_empty());
}

#[test]
fn a_factory_rejection_is_terminal_without_breaking_a_registered_sibling() {
    use incular_platform::{
        PlatformOperationError, PlatformOperationErrorKind, PlatformViewCreationError,
        PlatformViewHostEvent,
    };
    use incular_widgets::{Column, FocusNode};
    use std::{cell::RefCell, rc::Rc};

    let rejected = PlatformViewController::new("not-registered", vec![7], TextDirection::Ltr);
    let accepted = PlatformViewController::new("registered", vec![9], TextDirection::Rtl);
    let views = [&rejected, &accepted];
    let nodes = [FocusNode::new(), FocusNode::new()];
    let created = Rc::new(RefCell::new(Vec::new()));
    for view in views {
        let created = created.clone();
        assert!(
            view.add_on_platform_view_created_listener(move |id| {
                created.borrow_mut().push(id);
            })
            .is_some()
        );
    }
    let report = PlatformViewCreationError {
        id: rejected.id(),
        error: PlatformOperationError::with_context(
            PlatformOperationErrorKind::RejectedByPlatform,
            "No native factory registered for not-registered",
        ),
    };
    let reports = Rc::new(RefCell::new(Vec::new()));
    let scene = Column::new(views.into_iter().zip(&nodes).map(|(view, node)| {
        SizedBox::new()
            .width(200.)
            .height(100.)
            .child(PlatformViewSurface::new(view.clone()).focus_node(node.clone()))
    }));
    let mut runtime = Runtime::new(scene.into()).unwrap();
    runtime.observe_platform_view_creation_error({
        let reports = reports.clone();
        move |report| reports.borrow_mut().push(report.clone())
    });
    send_view_event(
        &mut runtime,
        PlatformViewHostEvent::CreationFailed(report.clone()),
    );
    assert!(reports.borrow().is_empty(), "no request has been issued");
    runtime.run_frame(desktop_constraints()).unwrap();

    let mut creations = Vec::new();
    for command in runtime.take_platform_view_commands() {
        if let PlatformViewCommand::Create {
            id,
            view_type,
            creation_params,
            layout_direction,
            initial_layout,
        } = command
        {
            creations.push((id, view_type.clone(), creation_params, layout_direction));
            assert_eq!(initial_layout.unwrap().size, Size::new(200., 100.));
            let response = if view_type == "registered" {
                PlatformViewHostEvent::Created(id)
            } else {
                assert_eq!(view_type, "not-registered");
                PlatformViewHostEvent::CreationFailed(report.clone())
            };
            send_view_event(&mut runtime, response);
        }
    }
    assert_eq!(
        creations,
        [
            (
                rejected.id(),
                "not-registered".to_owned(),
                vec![7],
                TextDirection::Ltr
            ),
            (
                accepted.id(),
                "registered".to_owned(),
                vec![9],
                TextDirection::Rtl
            ),
        ]
    );
    assert_eq!(*reports.borrow(), std::slice::from_ref(&report));
    assert_eq!(*created.borrow(), [accepted.id()]);
    assert_eq!(rejected.creation_error(), Some(report.error.clone()));
    assert_eq!(accepted.creation_error(), None);
    assert!(!rejected.awaiting_creation() && !rejected.is_created());
    assert!(accepted.is_created());

    send_view_event(
        &mut runtime,
        PlatformViewHostEvent::CreationFailed(report.clone()),
    );
    send_view_event(&mut runtime, PlatformViewHostEvent::Created(rejected.id()));
    send_view_event(
        &mut runtime,
        PlatformViewHostEvent::CreationFailed(PlatformViewCreationError {
            id: accepted.id(),
            error: report.error.clone(),
        }),
    );
    assert!(accepted.is_created() && accepted.creation_error().is_none());
    send_view_event(&mut runtime, PlatformViewHostEvent::Focused(accepted.id()));
    send_view_event(&mut runtime, PlatformViewHostEvent::Focused(rejected.id()));
    assert!(nodes[1].has_primary_focus());
    assert!(!nodes[0].has_focus());
    assert_eq!(*reports.borrow(), std::slice::from_ref(&report));
    assert_eq!(*created.borrow(), [accepted.id()]);
    assert!(
        rejected
            .add_on_platform_view_created_listener(|_| unreachable!())
            .is_none()
    );

    // A rejected request has no native target. Neither rebuilt placement,
    // lifecycle cleanup nor direct pointer/focus traffic may target it.
    rejected.dispatch_pointer_event(PlatformViewPointerEvent {
        pointer: 1,
        kind: PointerDeviceKind::Touch,
        phase: PointerPhase::Down,
        local_position: Offset::new(3., 4.),
        buttons: 1,
        embedder_id: 0,
    });
    rejected.clear_focus();
    rejected.set_layout_direction(TextDirection::Rtl);
    runtime
        .run_frame(Constraints::tight(Size::new(600., 300.)))
        .unwrap();
    assert!(
        runtime
            .take_platform_view_commands()
            .iter()
            .all(|cmd| cmd.id() != rejected.id())
    );
    rejected.dispose();
    accepted.dispose();
    assert_eq!(
        runtime.take_platform_view_commands(),
        [PlatformViewCommand::Dispose { id: accepted.id() }],
    );
}

#[test]
fn embedded_view_placement_obeys_a_custom_rectangular_paint_clip() {
    use incular_config::Clip;
    use incular_widgets::{ClipRect, ClipShape, CustomClipper};

    struct WindowClip(f32);
    impl CustomClipper for WindowClip {
        fn get_clip(&self, size: Size) -> ClipShape {
            ClipShape::Rect(rect(self.0, 10., size.width / 2., size.height - 20.))
        }
    }

    let controller = native_view();
    let build = |left, clip| {
        Widget::from(
            ClipRect::new(PlatformViewSurface::new(controller.clone()))
                .custom_clipper(WindowClip(left))
                .clip_behavior(clip),
        )
    };
    let mut runtime = Runtime::new(build(20., Clip::HardEdge)).unwrap();
    let root = runtime.tree().root().unwrap();
    let bounds = rect(0., 0., 200., 120.);
    let frame = |runtime: &mut Runtime| {
        runtime.run_frame(constraints()).unwrap();
        runtime.take_platform_view_commands()
    };
    let initial = frame(&mut runtime);
    assert!(
        matches!(initial.first(), Some(PlatformViewCommand::Create { id, .. }) if *id == controller.id())
    );
    let expect_place = |visible_bounds| PlatformViewCommand::Place {
        id: controller.id(),
        bounds,
        visible_bounds,
        visible: true,
    };
    assert_eq!(initial[1..], [expect_place(rect(20., 10., 100., 100.))]);

    for (left, clip, expected) in [
        (60., Clip::HardEdge, rect(60., 10., 100., 100.)),
        (60., Clip::None, bounds),
        (20., Clip::HardEdge, rect(20., 10., 100., 100.)),
    ] {
        runtime.schedule_update(root, build(left, clip)).unwrap();
        assert_eq!(frame(&mut runtime), [expect_place(expected)]);
    }
}

#[test]
fn an_embedded_view_reuses_the_painted_rect_for_live_reclip() {
    use incular_widgets::{ClipReclip, ClipRect, ClipShape, CustomClipper};
    use std::{cell::Cell, rc::Rc};

    struct MovingClip {
        left: Rc<Cell<f32>>,
        calls: Rc<Cell<u32>>,
        signal: ClipReclip,
    }
    impl CustomClipper for MovingClip {
        fn get_clip(&self, size: Size) -> ClipShape {
            self.calls.set(self.calls.get() + 1);
            ClipShape::Rect(rect(
                self.left.get(),
                10.,
                size.width / 2.,
                size.height - 20.,
            ))
        }

        fn reclip(&self) -> Option<ClipReclip> {
            Some(self.signal.clone())
        }
    }

    let controller = native_view();
    let left = Rc::new(Cell::new(20.));
    let calls = Rc::new(Cell::new(0));
    let signal = ClipReclip::default();
    let root =
        ClipRect::new(PlatformViewSurface::new(controller.clone())).custom_clipper(MovingClip {
            left: left.clone(),
            calls: calls.clone(),
            signal: signal.clone(),
        });
    let mut runtime = Runtime::new(root.into()).unwrap();
    runtime.run_frame(constraints()).unwrap();
    let _ = runtime.take_platform_view_commands();
    let prior_calls = calls.get();

    left.set(60.);
    signal.notify();
    runtime.run_frame(constraints()).unwrap();
    assert_eq!(
        runtime.take_platform_view_commands(),
        [PlatformViewCommand::Place {
            id: controller.id(),
            bounds: rect(0., 0., 200., 120.),
            visible_bounds: rect(60., 10., 100., 100.),
            visible: true,
        }]
    );
    assert_eq!(
        calls.get(),
        prior_calls + 1,
        "host bounds reuse the painted clip"
    );

    runtime.request_frame();
    runtime.run_frame(constraints()).unwrap();
    assert!(runtime.take_platform_view_commands().is_empty());
    assert_eq!(calls.get(), prior_calls + 1);
}

/// The answer Windows and Linux give: the app hears of it once, and no frame
/// asks the host for the view again.
#[test]
fn a_view_the_host_cannot_show_fails_once_and_is_not_asked_for_again() {
    use std::{cell::RefCell, rc::Rc};

    let view = PlatformViewController::new("map", Vec::new(), TextDirection::Ltr);
    let mut runtime = Runtime::new(padded(&view, 10.)).unwrap();
    let failures = Rc::new(RefCell::new(Vec::new()));
    runtime.observe_platform_view_creation_error({
        let failures = failures.clone();
        move |report| failures.borrow_mut().push(report.clone())
    });
    let refuse = |runtime: &mut Runtime| {
        let commands = runtime.take_platform_view_commands();
        for event in commands
            .iter()
            .filter_map(|command| command.unsupported_on("Linux"))
        {
            let _ = runtime.handle_platform_event(PlatformEvent::PlatformView(event));
        }
        commands.len()
    };
    runtime.run_frame(constraints()).unwrap();
    assert!(refuse(&mut runtime) > 0);
    assert!(view.has_creation_failed());
    assert_eq!(
        view.creation_error().map(|error| error.kind()),
        Some(PlatformOperationErrorKind::Unsupported)
    );

    let root = runtime.tree().root().expect("root");
    for padding in [10., 20., 30.] {
        runtime
            .schedule_update(root, padded(&view, padding))
            .unwrap();
        runtime.run_frame(constraints()).unwrap();
        assert_eq!(refuse(&mut runtime), 0);
    }
    assert_eq!(failures.borrow().len(), 1);
    assert_eq!(failures.borrow()[0].id, view.id());
}
