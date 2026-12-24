use std::collections::BTreeMap;

use incular_config::{Clip, Constraints, TextDirection};
use incular_core::{Offset, Rect, Size};
use incular_platform::{PlatformEvent, PlatformViewCommand, PlatformViewHostEvent, PlatformViewId};
use incular_runtime::Runtime;
use incular_widgets::{PlatformViewController, PlatformViewSurface, Positioned, Stack, Widget};

#[derive(Debug, PartialEq)]
struct View {
    factory: String,
    direction: TextDirection,
    bounds: Option<Rect>,
}

#[derive(Default)]
struct Host(BTreeMap<PlatformViewId, View>);

impl Host {
    fn process(&mut self, runtime: &mut Runtime) -> Vec<PlatformViewCommand> {
        let commands = runtime.take_platform_view_commands();
        for command in &commands {
            match command {
                PlatformViewCommand::Create {
                    id,
                    view_type,
                    layout_direction,
                    initial_layout,
                    ..
                } => {
                    assert!(
                        self.0
                            .insert(
                                *id,
                                View {
                                    factory: view_type.clone(),
                                    direction: *layout_direction,
                                    bounds: *initial_layout,
                                }
                            )
                            .is_none(),
                        "the fixture registers each native view once"
                    );
                    let _ = runtime.handle_platform_event(PlatformEvent::PlatformView(
                        PlatformViewHostEvent::Created(*id),
                    ));
                }
                PlatformViewCommand::Place {
                    id,
                    bounds,
                    visible_bounds,
                    visible,
                } => {
                    assert!(*visible);
                    assert_eq!(bounds, visible_bounds);
                    self.0
                        .get_mut(id)
                        .expect("placement requires an installed view")
                        .bounds = Some(*bounds);
                }
                PlatformViewCommand::Dispose { id } => {
                    assert!(self.0.remove(id).is_some());
                }
                other => panic!("unexpected host operation: {other:?}"),
            }
        }
        commands
    }
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(w, h))
}

fn layer(controller: &PlatformViewController, bounds: Rect) -> Widget {
    Positioned::new(PlatformViewSurface::new(controller.clone()))
        .left(bounds.origin.x)
        .top(bounds.origin.y)
        .width(bounds.size.width)
        .height(bounds.size.height)
        .into()
}

fn scene(children: impl IntoIterator<Item = Widget>) -> Widget {
    Stack::new(children).clip_behavior(Clip::None).into()
}

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 700.)))
        .unwrap();
}

#[test]
fn host_resizes_only_the_addressed_view_and_can_update_its_offset_after_creation() {
    let a = PlatformViewController::new("webview", vec![], TextDirection::Ltr);
    let b = PlatformViewController::new("webview", vec![], TextDirection::Rtl);
    let first = rect(0., 0., 100., 100.);
    let build = |bounds| scene([layer(&a, first), layer(&b, bounds)]);
    let mut runtime = Runtime::new(build(rect(0., 0., 200., 300.))).unwrap();
    let mut host = Host::default();
    frame(&mut runtime);
    let initial = host.process(&mut runtime);
    assert!(a.is_created() && b.is_created());
    assert_eq!(host.0[&a.id()].bounds, Some(first));
    assert_eq!(host.0[&a.id()].direction, TextDirection::Ltr);
    assert_eq!(host.0[&b.id()].bounds, Some(rect(0., 0., 200., 300.)));
    assert_eq!(host.0[&b.id()].direction, TextDirection::Rtl);
    assert_eq!(host.0[&b.id()].factory, "webview");
    let creations: Vec<_> = initial
        .iter()
        .filter_map(|command| match command {
            PlatformViewCommand::Create {
                id,
                view_type,
                layout_direction,
                initial_layout,
                ..
            } => Some((*id, view_type.as_str(), *layout_direction, *initial_layout)),
            _ => None,
        })
        .collect();
    assert_eq!(
        creations,
        [
            (a.id(), "webview", TextDirection::Ltr, Some(first)),
            (
                b.id(),
                "webview",
                TextDirection::Rtl,
                Some(rect(0., 0., 200., 300.))
            ),
        ]
    );

    let root = runtime.tree().root().unwrap();
    for bounds in [rect(0., 0., 500., 500.), rect(10., 20., 500., 500.)] {
        runtime.schedule_update(root, build(bounds)).unwrap();
        frame(&mut runtime);
        assert_eq!(
            host.process(&mut runtime),
            [PlatformViewCommand::Place {
                id: b.id(),
                bounds,
                visible_bounds: bounds,
                visible: true,
            }]
        );
        assert_eq!(host.0[&a.id()].bounds, Some(first));
        assert_eq!(host.0[&b.id()].bounds, Some(bounds));
    }

    frame(&mut runtime);
    assert!(host.process(&mut runtime).is_empty());
}

#[test]
fn two_layoutless_views_are_installed_and_disposal_leaves_the_other_live() {
    let a = PlatformViewController::new("webview", vec![], TextDirection::Ltr);
    let b = PlatformViewController::new("webview", vec![], TextDirection::Rtl);
    assert!(a.create_without_layout());
    assert!(b.create_without_layout());
    let mut runtime = Runtime::new(scene([
        layer(&a, rect(0., 0., 0., 0.)),
        layer(&b, rect(10., 20., 0., 0.)),
    ]))
    .unwrap();
    let mut host = Host::default();
    frame(&mut runtime);
    let commands = host.process(&mut runtime);
    assert_eq!(commands.len(), 2);
    assert!(commands.iter().all(|command| matches!(
        command,
        PlatformViewCommand::Create {
            initial_layout: None,
            ..
        }
    )));
    assert_eq!(host.0.len(), 2);
    assert!(a.is_created() && b.is_created());
    for id in [a.id(), b.id()] {
        assert_eq!(host.0[&id].factory, "webview");
        assert_eq!(host.0[&id].bounds, None);
    }

    b.dispose();
    assert_eq!(
        host.process(&mut runtime),
        [PlatformViewCommand::Dispose { id: b.id() }]
    );
    assert!(a.is_created() && b.is_disposed());
    assert_eq!(host.0.keys().copied().collect::<Vec<_>>(), [a.id()]);
    frame(&mut runtime);
    assert!(host.process(&mut runtime).is_empty());
}

#[test]
fn a_layout_required_view_does_not_publish_a_position_before_creation() {
    let view = PlatformViewController::new("webview", vec![], TextDirection::Ltr);
    let mut runtime = Runtime::new(scene([layer(&view, rect(0., 0., 0., 0.))])).unwrap();
    let mut host = Host::default();
    frame(&mut runtime);
    assert!(host.process(&mut runtime).is_empty());
    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root, scene([layer(&view, rect(10., 20., 0., 0.))]))
        .unwrap();
    frame(&mut runtime);
    assert!(view.awaiting_creation());
    assert!(host.process(&mut runtime).is_empty());

    let bounds = rect(10., 20., 100., 100.);
    runtime
        .schedule_update(root, scene([layer(&view, bounds)]))
        .unwrap();
    frame(&mut runtime);
    let commands = host.process(&mut runtime);
    assert!(
        matches!(commands.first(), Some(PlatformViewCommand::Create {
        initial_layout: Some(initial), ..
    }) if *initial == bounds)
    );
    assert!(view.is_created());
    assert_eq!(host.0[&view.id()].bounds, Some(bounds));
}

#[test]
fn changing_the_embedded_id_updates_only_the_existing_transparent_semantic_leaf() {
    use incular_accessibility::MobileAccessibilityProjection;
    use incular_semantics::SemanticsHitTestBehavior;
    use incular_widgets::Semantics;

    let original = PlatformViewController::new("webview", vec![], TextDirection::Ltr);
    let replacement = PlatformViewController::new("webview", vec![], TextDirection::Ltr);
    let build = |controller| {
        Widget::from(
            Semantics::new(scene([layer(controller, rect(0., 0., 20., 20.))])).container(true),
        )
    };
    let mut runtime = Runtime::new(build(&original)).unwrap();
    let attach = |runtime: &mut Runtime, controller: &PlatformViewController| {
        frame(runtime);
        assert!(runtime.take_platform_view_commands().iter().any(|command| {
            matches!(command, PlatformViewCommand::Create { id, .. } if *id == controller.id())
        }));
        let _ = runtime.handle_platform_event(PlatformEvent::PlatformView(
            PlatformViewHostEvent::Created(controller.id()),
        ));
        frame(runtime);
    };
    attach(&mut runtime, &original);
    let leaf = |runtime: &Runtime, controller: &PlatformViewController| {
        let tree = runtime.tree().semantics();
        let entry = tree
            .iter()
            .find_map(|(_, node)| {
                (node.state.platform_view_id == Some(controller.id().0)).then_some(node)
            })
            .expect("live platform view is represented in the semantic scene");
        assert!(entry.state.container && entry.children.is_empty());
        assert_eq!(
            entry.state.hit_test_behavior,
            SemanticsHitTestBehavior::Transparent
        );
        assert_eq!(entry.bounds, rect(0., 0., 20., 20.));
        entry.id
    };
    let mut projection = MobileAccessibilityProjection::new();
    let first = leaf(&runtime, &original);
    assert!(projection.sync(runtime.tree().semantics()).is_some());
    let native_id = projection.native_node_id(first).unwrap();
    runtime
        .tree_mut()
        .mark_platform_view_semantics(original.id());
    runtime.request_frame();
    frame(&mut runtime);
    assert!(projection.sync(runtime.tree().semantics()).is_none());

    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, build(&replacement)).unwrap();
    attach(&mut runtime, &replacement);
    let next = leaf(&runtime, &replacement);
    assert_eq!(next, first);
    let changed = projection.sync(runtime.tree().semantics()).unwrap();
    assert!(changed.removed.is_empty());
    assert_eq!(changed.nodes.len(), 1);
    assert_eq!(
        changed
            .nodes
            .iter()
            .filter(|update| update.native_id == native_id)
            .count(),
        1
    );
    assert!(changed.nodes.iter().any(|update| {
        update.native_id == native_id
            && update.semantic.state.platform_view_id == Some(replacement.id().0)
    }));
    assert!(projection.sync(runtime.tree().semantics()).is_none());
}

#[test]
fn an_unlaid_or_zero_size_view_does_not_receive_pointer_events() {
    use incular_core::{
        InputEvent, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, PointerSampleMetadata,
    };

    let view = PlatformViewController::new("webview", vec![], TextDirection::Ltr);
    assert!(view.create_without_layout());
    let build = |dimensions| scene([layer(&view, rect(0., 0., dimensions, dimensions))]);
    let mut runtime = Runtime::new(build(0.)).unwrap();
    let tap = |runtime: &mut Runtime| {
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let _ = runtime.handle_input(InputEvent::PointerWithMetadata {
                pointer: 1,
                device: 2,
                kind: PointerDeviceKind::Touch,
                buttons: if phase == PointerPhase::Down {
                    PRIMARY_POINTER_BUTTON
                } else {
                    0
                },
                button: Some(PRIMARY_POINTER_BUTTON),
                phase,
                position: Offset::new(10., 10.),
                sample: PointerSampleMetadata::default(),
            });
        }
        runtime.take_platform_view_commands()
    };
    assert!(
        !tap(&mut runtime)
            .iter()
            .any(|command| matches!(command, PlatformViewCommand::Pointer { .. }))
    );

    let mut host = Host::default();
    frame(&mut runtime);
    assert!(matches!(
        host.process(&mut runtime).as_slice(),
        [PlatformViewCommand::Create { .. }]
    ));
    assert!(view.is_created());
    assert!(tap(&mut runtime).is_empty());
    runtime
        .schedule_update(runtime.tree().root().unwrap(), build(100.))
        .unwrap();
    frame(&mut runtime);
    host.process(&mut runtime);
    let events = tap(&mut runtime);
    assert_eq!(events.len(), 2);
    for (command, phase) in events.iter().zip([PointerPhase::Down, PointerPhase::Up]) {
        let PlatformViewCommand::Pointer { id, event } = command else {
            panic!("expected a view-local pointer event");
        };
        assert_eq!(*id, view.id());
        assert_eq!(event.phase, phase);
        assert_eq!(event.local_position, Offset::new(10., 10.));
    }
}

#[test]
fn cancelling_the_second_touch_leaves_the_first_views_stream_alive() {
    use incular_core::{
        InputEvent, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, PointerSampleMetadata,
    };
    use incular_widgets::{GestureRecognizerFactoryWithHandlers, VerticalDragGestureRecognizer};

    let view = PlatformViewController::new("webview", vec![], TextDirection::Rtl);
    let recognizer =
        GestureRecognizerFactoryWithHandlers::<VerticalDragGestureRecognizer>::with_initializer(
            |_| {},
        );
    let surface = PlatformViewSurface::new(view.clone()).gesture_recognizers([recognizer]);
    let mut runtime = Runtime::new(scene([Positioned::new(surface)
        .left(10.)
        .top(20.)
        .width(150.)
        .height(150.)
        .into()]))
    .unwrap();
    frame(&mut runtime);
    Host::default().process(&mut runtime);
    let mut events = Vec::new();
    for (pointer, phase, local) in [
        (1, PointerPhase::Down, Offset::new(10., 10.)),
        (2, PointerPhase::Down, Offset::new(20., 10.)),
        (2, PointerPhase::Cancel, Offset::new(20., 10.)),
        (1, PointerPhase::Move, Offset::new(10., 45.)),
        (1, PointerPhase::Up, Offset::new(10., 45.)),
    ] {
        let _ = runtime.handle_input(InputEvent::PointerWithMetadata {
            pointer,
            device: 2,
            kind: PointerDeviceKind::Touch,
            buttons: if matches!(phase, PointerPhase::Up | PointerPhase::Cancel) {
                0
            } else {
                PRIMARY_POINTER_BUTTON
            },
            button: matches!(phase, PointerPhase::Down | PointerPhase::Up)
                .then_some(PRIMARY_POINTER_BUTTON),
            phase,
            position: Offset::new(10., 20.) + local,
            sample: PointerSampleMetadata::default(),
        });
        for command in runtime.take_platform_view_commands() {
            let PlatformViewCommand::Pointer { id, event } = command else {
                panic!("unexpected command during a touch batch");
            };
            assert_eq!(id, view.id());
            events.push((event.pointer, event.phase, event.local_position));
        }
    }
    let first: Vec<_> = events
        .iter()
        .filter(|(pointer, ..)| *pointer == 1)
        .map(|(_, phase, local)| (*phase, *local))
        .collect();
    assert_eq!(
        first,
        [
            (PointerPhase::Down, Offset::new(10., 10.)),
            (PointerPhase::Move, Offset::new(10., 45.)),
            (PointerPhase::Up, Offset::new(10., 45.)),
        ]
    );
    let second: Vec<_> = events
        .iter()
        .filter(|(pointer, ..)| *pointer == 2)
        .map(|(_, phase, _)| *phase)
        .collect();
    assert!(
        second.is_empty() || second == [PointerPhase::Down, PointerPhase::Cancel],
        "{events:?}"
    );
}

#[test]
fn mounted_android_view_resizes_through_host_placement_without_recreating() {
    check_mounted_android_resize(
        rect(300., 250., 200., 200.),
        &[
            rect(350., 300., 100., 100.),
            rect(375., 300., 50., 100.),
            rect(375., 325., 50., 50.),
        ],
    );
}

#[test]
fn android_view_sends_a_shrink_to_the_host_without_a_texture_acknowledgment() {
    check_mounted_android_resize(rect(300., 300., 200., 100.), &[rect(350., 325., 100., 50.)]);
}

fn check_mounted_android_resize(initial_bounds: Rect, resized_bounds: &[Rect]) {
    use std::{cell::RefCell, rc::Rc};

    use incular_rendering::PaintCommand;
    use incular_widgets::{Align, AndroidView, SizedBox};

    let created = Rc::new(RefCell::new(Vec::new()));
    let view = |size: Size| {
        let created = created.clone();
        Widget::from(Align::new(
            incular_config::Alignment::CENTER,
            SizedBox::from_size(size).child(
                AndroidView::new("webview")
                    .layout_direction(TextDirection::Ltr)
                    .on_platform_view_created(move |id| created.borrow_mut().push(id)),
            ),
        ))
    };
    let mut runtime = Runtime::new(view(initial_bounds.size)).unwrap();
    let snapshot = |runtime: &mut Runtime| {
        let (paint, _) = runtime
            .run_frame(Constraints::tight(Size::new(800., 700.)))
            .unwrap();
        assert!(
            !paint.expanded().commands().iter().any(|command| matches!(
                command,
                PaintCommand::PushClip { .. }
                    | PaintCommand::PushClipRectDifference { .. }
                    | PaintCommand::PushClipRRect { .. }
            )),
            "the host-owned view must not introduce an unrelated wgpu clip"
        );
        runtime.take_platform_view_commands()
    };
    let initial = snapshot(&mut runtime);
    let [
        PlatformViewCommand::Create {
            id, initial_layout, ..
        },
        PlatformViewCommand::Place {
            id: placed,
            bounds,
            visible_bounds,
            visible: true,
        },
    ] = initial.as_slice()
    else {
        panic!("expected one host create and first placement, got {initial:?}");
    };
    let id = *id;
    assert_eq!(*placed, id);
    assert_eq!(*initial_layout, Some(initial_bounds));
    assert_eq!(Some(*bounds), *initial_layout);
    assert_eq!(*visible_bounds, *bounds);
    assert!(created.borrow().is_empty());
    let _ = runtime.handle_platform_event(PlatformEvent::PlatformView(
        PlatformViewHostEvent::Created(id),
    ));
    assert_eq!(created.borrow().as_slice(), [id]);
    assert!(snapshot(&mut runtime).is_empty());

    let root = runtime.tree().root().unwrap();
    for &bounds in resized_bounds {
        runtime.schedule_update(root, view(bounds.size)).unwrap();
        assert_eq!(
            snapshot(&mut runtime),
            [PlatformViewCommand::Place {
                id,
                bounds,
                visible_bounds: bounds,
                visible: true,
            }],
            "resize sends one immediate placement to the existing host view"
        );
        assert!(snapshot(&mut runtime).is_empty());
        assert_eq!(created.borrow().as_slice(), [id]);
    }
}

#[test]
fn flutter_engine_add_remove_and_cancel_packets_keep_a_platform_view_usable() {
    use incular_core::{PointerDeviceKind, PointerPhase, time::Instant};
    use incular_widgets::{
        GestureRecognizerFactoryWithHandlers, PlatformViewHitTestBehavior,
        VerticalDragGestureRecognizer,
        internal::{ConvertedPointerKind, PointerData, PointerDataChange as Data},
    };
    use std::{convert::Infallible, time::Duration};

    let view = PlatformViewController::new("webview", vec![], TextDirection::Rtl);
    let recognizer =
        GestureRecognizerFactoryWithHandlers::<VerticalDragGestureRecognizer>::with_initializer(
            |_| {},
        );
    let surface = PlatformViewSurface::new(view.clone())
        .hit_test_behavior(PlatformViewHitTestBehavior::Opaque)
        .gesture_recognizers([recognizer]);
    let mut runtime = Runtime::new(surface.into()).unwrap();
    frame(&mut runtime);
    Host::default().process(&mut runtime);
    assert!(view.is_created());

    const VIEW: u64 = 0;
    const DPR: f64 = 2.5;
    let start = Instant::now();
    let make = |change, pointer, logical: Offset, ms| PointerData {
        view_id: VIEW,
        device: 0,
        pointer,
        embedder_id: pointer,
        kind: PointerDeviceKind::Touch,
        physical_position: Offset::new(logical.x * DPR as f32, logical.y * DPR as f32),
        ..PointerData::new(change, start + Duration::from_millis(ms))
    };
    let p1 = Offset::new(10., 10.);
    let p2 = Offset::new(20., 10.);

    // Exact ordering from the untranslated engine records in the pinned
    // rendering original, including Remove without Up and a later Move
    // after re-adding the first pointer without another Down.
    let mut identities = Vec::new();
    for packet in [
        [
            make(Data::Add, 1, Offset::ZERO, 0),
            make(Data::Down, 1, p1, 1),
            make(Data::Remove, 1, p1, 2),
        ],
        [
            make(Data::Add, 2, Offset::ZERO, 3),
            make(Data::Down, 2, p2, 4),
            make(Data::Cancel, 2, p2, 5),
        ],
        [
            make(Data::Add, 1, Offset::ZERO, 6),
            make(Data::Move, 1, p1, 7),
            make(Data::Remove, 1, p1, 8),
        ],
    ] {
        runtime
            .handle_pointer_data_packet_checked(VIEW, DPR, packet, |record| {
                assert_eq!(record.view_id, VIEW);
                assert!(matches!(record.kind, ConvertedPointerKind::Contact { .. }));
                identities.push(record.embedder_id);
                Ok::<(), Infallible>(())
            })
            .unwrap();
    }
    assert_eq!(identities, [1, 1, 1, 2, 2, 2, 1, 1, 1]);
    assert!(view.is_created());
    let _ = runtime.take_platform_view_commands();

    // Extra recovery control: the same mounted view must still receive a
    // complete fresh touch on the original device with its exact identity.
    let end = Offset::new(30., 55.);
    runtime.handle_pointer_data_packet(
        VIEW,
        DPR,
        [
            make(Data::Add, 3, Offset::ZERO, 12),
            make(Data::Down, 3, Offset::new(30., 15.), 13),
            make(Data::Move, 3, end, 14),
            make(Data::Up, 3, end, 15),
            make(Data::Remove, 3, end, 16),
        ],
    );
    let received: Vec<_> = runtime
        .take_platform_view_commands()
        .into_iter()
        .filter_map(|command| match command {
            PlatformViewCommand::Pointer { id, event } => {
                assert_eq!(id, view.id());
                Some((event.pointer, event.phase, event.local_position))
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        received,
        [
            (3, PointerPhase::Down, Offset::new(30., 15.)),
            (3, PointerPhase::Move, end),
            (3, PointerPhase::Up, end),
        ],
    );
}
