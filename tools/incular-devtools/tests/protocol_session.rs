//! Protocol session handling: window membership, picker, and selection
//! across streamed tree replacements.

use std::{collections::HashMap, sync::Arc, time::Instant};

use incular::prelude::{Column, Constraints, Size, Text, TextDirection};
use incular::runtime::Application;
use incular_devtools_protocol::{
    DevWindowId, ErrorCode, Message, PROTOCOL_VERSION, RequestMethod, ResponsePayload, TargetEvent,
    TreeDelta,
};
use incular_devtools_ui::{
    ProtocolSession,
    inspector::{ConnectionState, InspectorModel, ModelCell},
};

#[test]
fn opening_another_window_keeps_the_selection_and_closing_it_switches_cleanly() {
    check_window_membership_refresh(false);
}

#[test]
fn dropped_window_close_recovers_with_live_membership() {
    check_window_membership_refresh(true);
}

fn check_window_membership_refresh(dropped: bool) {
    use incular::prelude::{SizedBox, Widget};
    use incular_devtools_protocol::TargetInfo;

    let mut app = Application::new(|_| SizedBox::square(20.).into()).unwrap();
    let primary = app.primary_window();
    let first = DevWindowId::new(
        u64::from(primary.index()) + 1,
        u64::from(primary.generation()),
    );
    app.run_window_frame_at(
        primary,
        Constraints::tight(Size::new(200., 100.)),
        Instant::now(),
    )
    .unwrap();
    let original = app.devtools_widget_tree(first).unwrap();
    let TreeDelta::Snapshot { root, .. } = &original[0] else {
        panic!("first window snapshot");
    };
    let id = root.id;
    let before = app.devtools_node_details(id).unwrap();
    let mut state = InspectorModel::default();
    state.transition(ConnectionState::Connected, None, None);
    state.apply_tree(1, original);
    state.windows = app.devtools_windows();
    state.details = Some(before.clone());
    let selection_revision = state.selection_revision;

    let auxiliary = app
        .open_window(
            incular::platform::WindowOptions::default(),
            Widget::from(SizedBox::square(30.)),
        )
        .unwrap()
        .id();
    let second = DevWindowId::new(
        u64::from(auxiliary.index()) + 1,
        u64::from(auxiliary.generation()),
    );
    app.run_window_frame_at(
        auxiliary,
        Constraints::tight(Size::new(210., 110.)),
        Instant::now(),
    )
    .unwrap();
    let info = |app: &Application| {
        Box::new(TargetInfo {
            protocol_version: PROTOCOL_VERSION,
            framework_version: "test".into(),
            pid: 1,
            executable: "devtools-target".into(),
            platform: "test".into(),
            windows: app.devtools_windows(),
        })
    };
    let opened = info(&app);
    assert!(app.close_window(primary));
    let closed = info(&app);
    let replacement = app.devtools_widget_tree(second).unwrap();

    let model = Arc::new(ModelCell::new(state));
    let updates = Arc::new(tokio::sync::Notify::new());
    tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(async {
        let mut sink = futures_util::sink::drain();
                let mut session = ProtocolSession::new(model.clone(), updates.clone());
        for (info, change) in [(opened, false), (closed, true)] {
            let request_id = session.next_request_id();
            let lost = change && dropped;
            let event = if lost {
                TargetEvent::DroppedTelemetry { count: 1 }
            } else {
                TargetEvent::WindowsChanged
            };
            session.apply(Message::Event(event), 0, &mut sink).await;
            assert!(matches!(*session.pending_request(request_id).unwrap(), RequestMethod::GetTargetInfo));
            if lost {
                let stale_request = session.next_request_id() - 1;
                assert_ne!(stale_request, request_id);
                assert!(matches!(*session.pending_request(stale_request).unwrap(), RequestMethod::GetWidgetTree { window } if window == first));
                session.apply(Message::Response { request_id: stale_request, payload: Err(ErrorCode::StaleId) }, 0, &mut sink).await;
                assert!(model.lock().unwrap().error.is_none());
                assert_eq!(session.pending_count(), 1, "stale tree must not duplicate in-flight membership refresh");
            }
            session.apply(Message::Response { request_id, payload: Ok(ResponsePayload::TargetInfo(info)) }, 0, &mut sink).await;
            let state = model.lock().unwrap();
            if change {
                assert_eq!(state.active_window, Some(second));
                assert_eq!(state.windows.len(), 1);
                assert!(state.selected.is_none() && state.details.is_none());
                assert!(state.rows.is_empty());
                assert_eq!(session.pending_count(), 1);
                assert!(matches!(*session.pending_request(session.next_request_id() - 1).unwrap(), RequestMethod::GetWidgetTree { window } if window == second));
            } else {
                assert_eq!(state.active_window, Some(first));
                assert_eq!(state.windows.len(), 2);
                assert_eq!(state.selected_node(), Some(id));
                assert_eq!(state.details, Some(before.clone()));
                assert_eq!(state.selection_revision, selection_revision);
                assert!((session.pending_count() == 0), "opening an unrelated window does not refetch the active tree");
            }
        }
        let request_id = session.next_request_id() - 1;
        session.apply(Message::Response { request_id, payload: Ok(ResponsePayload::WidgetTree { deltas: replacement, tree_revision: 1 }) }, 0, &mut sink).await;
        let state = model.lock().unwrap();
        assert_eq!(state.active_window, Some(second));
        assert!(!state.rows.is_empty());
        assert_ne!(state.selected_node(), Some(id));
    });
}

#[test]
fn a_delayed_window_list_cannot_restore_a_retired_window() {
    use incular_devtools_protocol::{TargetInfo, WindowSummary};
    let old = DevWindowId::new(2, 10);
    let live = DevWindowId::new(2, 11);
    let info = |window: DevWindowId| {
        Box::new(TargetInfo {
            protocol_version: PROTOCOL_VERSION,
            framework_version: "test".into(),
            pid: 1,
            executable: "devtools-target".into(),
            platform: "test".into(),
            windows: vec![WindowSummary {
                id: window,
                title: "Window".into(),
                logical_size: [200., 120.],
                scale_factor: 1.,
            }],
        })
    };
    let mut state = InspectorModel::default();
    state.transition(ConnectionState::Connected, None, None);
    state.active_window = Some(old);
    state.windows = info(old).windows;
    let model = Arc::new(ModelCell::new(state));
    let updates = Arc::new(tokio::sync::Notify::new());
    tokio::runtime::Builder::new_current_thread()
        .build().unwrap().block_on(async {
            let mut sink = futures_util::sink::drain();
                        let mut session = ProtocolSession::new(model.clone(), updates.clone());
            for _ in 0..2 {
                session.apply(Message::Event(TargetEvent::WindowsChanged), 0, &mut sink).await;
            }
            for (request_id, window) in [(2, live), (1, old)] {
                session.apply(Message::Response { request_id, payload: Ok(ResponsePayload::TargetInfo(info(window))) }, 0, &mut sink).await;
                let state = model.lock().unwrap();
                assert_eq!(state.active_window, Some(live));
                assert_eq!(state.windows[0].id, live);
            }
            assert_eq!(session.pending_count(), 1);
            assert!(matches!(*session.pending_request(3).unwrap(), RequestMethod::GetWidgetTree { window } if window == live));

            // Reconnecting starts a new request sequence on the same model.
            session = ProtocolSession::new(model.clone(), updates.clone());
            let mut hello = info(live);
            hello.windows.clear();
            session.apply(Message::Response { request_id: 0, payload: Ok(ResponsePayload::TargetInfo(hello)) }, 0, &mut sink).await;
            assert!(matches!(*session.pending_request(1).unwrap(), RequestMethod::GetTargetInfo));
            let reconnected = DevWindowId::new(2, 12);
            session.apply(Message::Response { request_id: 1, payload: Ok(ResponsePayload::TargetInfo(info(reconnected))) }, 0, &mut sink).await;
            assert_eq!(model.lock().unwrap().active_window, Some(reconnected));
        });
}

#[test]
fn repeated_selected_descriptor_refetches_details_without_changing_selection() {
    use incular::prelude::{Center, SizedBox, Widget};
    let mut app = Application::new(|_| {
        Center::new(Widget::from(SizedBox::square(20.)).with_key("layout-only")).into()
    })
    .unwrap();
    let primary = app.primary_window();
    let window = DevWindowId::new(
        u64::from(primary.index()) + 1,
        u64::from(primary.generation()),
    );
    let snapshot = |app: &mut Application, size| {
        app.run_window_frame_at(primary, Constraints::tight(size), Instant::now())
            .unwrap();
        app.devtools_widget_tree(window).unwrap().pop().unwrap()
    };
    let initial = snapshot(&mut app, Size::new(200., 120.));
    let TreeDelta::Snapshot { root, nodes, .. } = &initial else {
        panic!("snapshot");
    };
    let root = root.as_ref().clone();
    let node = nodes
        .iter()
        .find(|node| {
            node.key
                .as_deref()
                .is_some_and(|key| key.contains("layout-only"))
        })
        .unwrap()
        .clone();
    let id = node.id;
    let before = app.devtools_node_details(id).unwrap();
    assert_eq!(snapshot(&mut app, Size::new(280., 140.)), initial);
    let after = app.devtools_node_details(id).unwrap();
    assert_eq!(before.state.world_bounds, Some([90., 50., 20., 20.]));
    assert_eq!(after.state.world_bounds, Some([130., 60., 20., 20.]));

    let mut state = InspectorModel::default();
    state.apply_tree(1, [initial]);
    assert!(state.select_node(id));
    let revision = state.selection_revision;
    state.details = Some(before);
    let model = Arc::new(ModelCell::new(state));
    let updates = Arc::new(tokio::sync::Notify::new());
    tokio::runtime::Builder::new_current_thread()
        .build().unwrap().block_on(async {
            let mut sink = futures_util::sink::drain();
                        let mut session = ProtocolSession::new(model.clone(), updates.clone());
            for (node, tree_revision) in [(root, 2), (node, 3)] {
                session.apply(Message::Event(TargetEvent::WidgetTreeDeltas {
                        window, deltas: vec![TreeDelta::Update { node: Box::new(node) }], tree_revision,
                    }), 0, &mut sink).await;
                assert_eq!(session.pending_count(), usize::from(tree_revision == 3));
            }
            assert!(matches!(*session.pending_request(1).unwrap(), RequestMethod::GetNodeDetails { id: requested } if requested == id));
            session.apply(Message::Response { request_id: 1, payload: Ok(ResponsePayload::NodeDetails(Box::new(after.clone()))) }, 0, &mut sink).await;
            let state = model.lock().unwrap();
            assert_eq!(state.selected_node(), Some(id));
            assert_eq!(state.selection_revision, revision);
            assert_eq!(state.details, Some(after));
            assert_eq!(state.tree_revision, 3);
            assert!(state.rows.iter().any(|row| row.id == id));
        });
}

#[test]
fn streamed_ancestor_replacement_keeps_the_reparented_inspector_selection() {
    use incular::prelude::{
        Align, Alignment, KeyedSubtree, Padding, ValueListenableBuilder, ValueNotifier, Widget,
    };
    use incular::widgets::GlobalKey;
    use incular_devtools_protocol::DevWidgetId;
    let step = ValueNotifier::new(0);
    let mut app = Application::new({
        let step = step.clone();
        let retained = Widget::from(KeyedSubtree::new(
            GlobalKey::new(),
            Column::new([Text::new("Retained descendant").text_direction(TextDirection::Ltr)]),
        ));
        move |_| {
            ValueListenableBuilder::new(step.clone(), {
                let retained = retained.clone();
                move |_, step, _| {
                    Column::new([match step {
                        0 => Widget::from(Padding::all(9., retained.clone())),
                        1 => Widget::from(Align::new(Alignment::TOP_LEFT, retained.clone())),
                        _ => Text::new("Replacement")
                            .text_direction(TextDirection::Ltr)
                            .into(),
                    }])
                    .into()
                }
            })
            .into()
        }
    })
    .unwrap();
    let primary = app.primary_window();
    let window = DevWindowId::new(
        u64::from(primary.index()) + 1,
        u64::from(primary.generation()),
    );
    let constraints = Constraints::tight(Size::new(200., 100.));
    let frame = |app: &mut Application| {
        app.run_window_frame_at(primary, constraints, Instant::now())
            .unwrap();
        app.devtools_widget_tree(window).unwrap().pop().unwrap()
    };
    let flatten = |snapshot: &TreeDelta| {
        let TreeDelta::Snapshot { root, nodes, .. } = snapshot else {
            panic!("widget tree snapshot");
        };
        std::iter::once(root.as_ref())
            .chain(nodes)
            .cloned()
            .map(|node| (node.id, node))
            .collect::<HashMap<_, _>>()
    };
    let delta =
        |before: &HashMap<DevWidgetId, incular_devtools_protocol::WidgetNode>,
         after: &HashMap<DevWidgetId, incular_devtools_protocol::WidgetNode>| {
            let mut deltas: Vec<_> = before
                .keys()
                .filter(|id| !after.contains_key(id))
                .map(|id| TreeDelta::Remove { id: *id })
                .collect();
            for (id, node) in after {
                match before.get(id) {
                    None => deltas.push(TreeDelta::Insert {
                        node: Box::new(node.clone()),
                    }),
                    Some(old) if old != node => deltas.push(TreeDelta::Update {
                        node: Box::new(node.clone()),
                    }),
                    Some(_) => {}
                }
            }
            deltas
        };

    let initial = frame(&mut app);
    let before = flatten(&initial);
    let leaf = before
        .values()
        .find(|node| node.label.as_deref() == Some("Retained descendant"))
        .unwrap()
        .id;
    let old_parent = before
        .values()
        .find(|node| node.type_name == "Padding")
        .unwrap()
        .id;
    let mut state = InspectorModel::default();
    state.apply_tree(1, [initial]);
    assert!(state.select_node(leaf));
    assert!(state.ancestor_path(leaf).contains(&old_parent));
    state.focus_subtree(Some(old_parent));
    let previous_selection_revision = state.selection_revision;
    let initial_details = app.devtools_node_details(leaf).unwrap();
    state.details = Some(initial_details.clone());

    step.set_value(1);
    let moved = flatten(&frame(&mut app));
    assert!(
        moved.contains_key(&leaf),
        "the actual target retained the selected leaf"
    );
    assert!(!moved.contains_key(&old_parent));
    let new_parent = moved
        .values()
        .find(|node| node.type_name == "Align")
        .unwrap()
        .id;
    let fresh_details = app.devtools_node_details(leaf).unwrap();
    assert_ne!(
        fresh_details.state.world_bounds,
        initial_details.state.world_bounds
    );
    let movement = delta(&before, &moved);

    step.set_value(2);
    let removed = flatten(&frame(&mut app));
    assert!(!removed.contains_key(&leaf));
    let removal = delta(&moved, &removed);
    let model = Arc::new(ModelCell::new(state));
    let updates = Arc::new(tokio::sync::Notify::new());
    tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(async {
        let mut sink = futures_util::sink::drain();
                let mut session = ProtocolSession::new(model.clone(), updates.clone());
        let old_request = session.next_request_id();
        assert!(session.request(&mut sink, RequestMethod::GetNodeDetails { id: leaf }).await);
        session.apply(Message::Event(TargetEvent::WidgetTreeDeltas { window, deltas: movement, tree_revision: 2 }), 0, &mut sink).await;
        {
            let state = model.lock().unwrap();
            assert_eq!(state.selected_node(), Some(leaf));
            assert_eq!(state.details, Some(initial_details.clone()));
            let path = state.ancestor_path(leaf);
            assert!(path.contains(&new_parent) && !path.contains(&old_parent));
            assert!(state.is_expanded(new_parent));
            assert!(state.selection_revision > previous_selection_revision);
            assert_eq!(state.focused_root, None);
        }
        let live = session.next_request_id() - 1;
        assert_ne!(live, old_request);
        assert!(matches!(*session.pending_request(live).unwrap(), RequestMethod::GetNodeDetails { id } if id == leaf));
        for (request_id, detail) in [(live, fresh_details.clone()), (old_request, initial_details)] {
            session.apply(Message::Response { request_id, payload: Ok(ResponsePayload::NodeDetails(Box::new(detail))) }, 0, &mut sink).await;
        }
        assert_eq!(model.lock().unwrap().details, Some(fresh_details));
        session.apply(Message::Event(TargetEvent::WidgetTreeDeltas { window, deltas: removal, tree_revision: 3 }), 0, &mut sink).await;
        let state = model.lock().unwrap();
        assert_eq!(state.selected_node(), None);
        assert!(state.details.is_none());
    });
}

#[test]
fn late_picker_events_from_the_old_window_do_not_interrupt_a_new_pick() {
    use incular_devtools_protocol::DevWidgetId;
    let first = DevWindowId::new(1, 0);
    let second = DevWindowId::new(2, 0);
    let mut state = InspectorModel::default();
    state.activate_window(first);
    state.begin_pick();
    state.choose_window(second);
    state.begin_pick();
    let model = Arc::new(ModelCell::new(state));
    let updates = Arc::new(tokio::sync::Notify::new());

    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(async {
            let mut sink = futures_util::sink::drain();
            let mut session = ProtocolSession::new(model.clone(), updates.clone());
            for old_event in [
                TargetEvent::InspectModeEnded { window: first },
                TargetEvent::WidgetSelectedByUser {
                    window: first,
                    id: DevWidgetId::new(1, 0),
                },
            ] {
                session.apply(Message::Event(old_event), 0, &mut sink).await;
                let state = model.lock().unwrap();
                assert_eq!(state.active_window, Some(second));
                assert!(
                    state.select_mode_active(),
                    "the new window still owns the picker"
                );
                assert_eq!(state.selected_node(), None);
                assert!((session.pending_count() == 0));
            }

            session
                .apply(
                    Message::Event(TargetEvent::InspectModeEnded { window: second }),
                    0,
                    &mut sink,
                )
                .await;
            assert!(!model.lock().unwrap().select_mode_active());
        });
}

#[test]
fn choosing_another_window_stops_the_previous_picker_first() {
    let first = DevWindowId::new(1, 0);
    let second = DevWindowId::new(2, 0);
    let mut state = InspectorModel::default();
    state.activate_window(first);
    assert!(matches!(state.begin_pick().as_slice(),
        [RequestMethod::StartInspectMode { window }] if *window == first));
    assert!(state.select_mode_active());
    assert!(matches!(state.choose_window(second).as_slice(),
        [RequestMethod::StopInspectMode { window: old }, RequestMethod::GetWidgetTree { window: new }]
            if *old == first && *new == second));
    assert_eq!(state.active_window, Some(second));
    assert!(!state.select_mode_active());
    assert!(state.choose_window(second).is_empty());
}

#[test]
fn a_pick_in_an_unloaded_window_replaces_the_tree_before_loading_details() {
    use incular::prelude::{Center, Widget, WindowOptions};
    let scene = |name| {
        Widget::from(Center::new(
            Text::new(name).text_direction(TextDirection::Ltr),
        ))
    };
    let mut app = Application::new(move |_| scene("First window")).unwrap();
    let first = app.primary_window();
    let second = app
        .open_window(WindowOptions::default(), scene("Second window"))
        .unwrap()
        .id();
    let mut capture = |window, name| {
        app.run_window_frame_at(
            window,
            Constraints::tight(Size::new(200., 100.)),
            Instant::now(),
        )
        .unwrap();
        let window = DevWindowId::new(
            u64::from(window.index()) + 1,
            u64::from(window.generation()),
        );
        let snapshot = app.devtools_widget_tree(window).unwrap().pop().unwrap();
        let TreeDelta::Snapshot { root, nodes, .. } = &snapshot else {
            panic!("expected the live window snapshot");
        };
        let leaf = std::iter::once(root.as_ref())
            .chain(nodes)
            .find(|node| node.label.as_deref() == Some(name))
            .unwrap();
        let details = app.devtools_node_details(leaf.id).unwrap();
        (window, snapshot, details)
    };
    let (first_window, first_snapshot, first_details) = capture(first, "First window");
    let (second_window, second_snapshot, second_details) = capture(second, "Second window");
    assert_ne!(first_details.id, second_details.id);
    let mut state = InspectorModel::default();
    state.apply_tree(9, [first_snapshot]);
    assert!(state.select_node(first_details.id));
    state.details = Some(first_details.clone());
    let model = Arc::new(ModelCell::new(state));
    let updates = Arc::new(tokio::sync::Notify::new());
    tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(async {
        let mut sink = futures_util::sink::drain();
                let mut session = ProtocolSession::new(model.clone(), updates.clone());
        let first_request = session.next_request_id();
        assert!(session.request(&mut sink, RequestMethod::GetNodeDetails { id: first_details.id }).await);
        let old_tree_request = session.next_request_id();
        assert!(session.request(&mut sink, RequestMethod::GetWidgetTree { window: first_window }).await);
        let new_tree_request = session.next_request_id();
        session.apply(Message::Event(TargetEvent::WidgetSelectedByUser { window: second_window, id: second_details.id }), 0, &mut sink).await;
        {
            let state = model.lock().unwrap();
            assert_eq!(state.active_window, Some(second_window));
            assert_eq!(state.selected_node(), Some(second_details.id));
            assert!(state.details.is_none(), "the old window's attributes must disappear immediately");
            assert!(state.nodes.is_empty() && state.rows.is_empty());
        }
        assert!(matches!(*session.pending_request(new_tree_request).unwrap(), RequestMethod::GetWidgetTree { window } if window == second_window));
        let first_snapshot = app.devtools_widget_tree(first_window).unwrap();
        for (request_id, payload) in [
            (first_request, ResponsePayload::NodeDetails(Box::new(first_details))),
            (old_tree_request, ResponsePayload::WidgetTree { tree_revision: 10, deltas: first_snapshot }),
            (new_tree_request, ResponsePayload::WidgetTree { tree_revision: 1, deltas: vec![second_snapshot] }),
        ] {
            session.apply(Message::Response { request_id, payload: Ok(payload) }, 0, &mut sink).await;
        }
        let details_request = session.next_request_id() - 1;
        assert!(matches!(*session.pending_request(details_request).unwrap(), RequestMethod::GetNodeDetails { id } if id == second_details.id));
        {
            let state = model.lock().unwrap();
            assert!(state.rows.iter().any(|row| row.id == second_details.id));
            assert!(state.details.is_none());
        }
        session.apply(Message::Response { request_id: details_request, payload: Ok(ResponsePayload::NodeDetails(Box::new(second_details.clone()))) }, 0, &mut sink).await;
        assert_eq!(model.lock().unwrap().details, Some(second_details));
    });
}

#[test]
fn a_streamed_root_replacement_requests_one_authoritative_snapshot() {
    use incular::prelude::{Center, Widget};
    use incular::runtime::Runtime;
    let first = Widget::from(Column::new([
        Text::new("Old root child").text_direction(TextDirection::Ltr)
    ]));
    let second = Widget::from(Center::new(
        Text::new("New root child").text_direction(TextDirection::Ltr),
    ));
    let mut runtime = Runtime::new(first).unwrap();
    let window = DevWindowId::new(1, 0);
    let snapshot = |runtime: &mut Runtime| {
        runtime
            .run_frame_at(Constraints::tight(Size::new(200., 100.)), Instant::now())
            .unwrap();
        let tree = runtime.tree();
        let (mut nodes, truncated) = tree.devtools_snapshot(tree.root().unwrap(), false);
        let root = Box::new(nodes.remove(0));
        TreeDelta::Snapshot {
            window,
            root,
            nodes,
            truncated,
        }
    };
    let first = snapshot(&mut runtime);
    let TreeDelta::Snapshot {
        root: old_root,
        nodes: old_nodes,
        ..
    } = &first
    else {
        unreachable!();
    };
    let old_id = old_root.id;
    let old_leaf = old_nodes
        .iter()
        .find(|node| node.label.as_deref() == Some("Old root child"))
        .unwrap()
        .id;
    let mut delta: Vec<_> = std::iter::once(old_root.as_ref())
        .chain(old_nodes)
        .map(|node| TreeDelta::Remove { id: node.id })
        .collect();
    let mut state = InspectorModel::default();
    state.apply_tree(1, [first]);
    assert!(state.select_node(old_leaf));

    runtime.tree_mut().mount(second).unwrap();
    let snapshot = snapshot(&mut runtime);
    let TreeDelta::Snapshot { root, nodes, .. } = &snapshot else {
        unreachable!();
    };
    let new_root = root.id;
    assert_ne!(new_root, old_id);
    delta.extend(
        std::iter::once(root.as_ref())
            .chain(nodes)
            .cloned()
            .map(|node| TreeDelta::Insert {
                node: Box::new(node),
            }),
    );
    let model = Arc::new(ModelCell::new(state));
    let updates = Arc::new(tokio::sync::Notify::new());
    tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(async {
        let mut sink = futures_util::sink::drain();
                let mut session = ProtocolSession::new(model.clone(), updates.clone());
        for _ in 0..2 {
            session.apply(Message::Event(TargetEvent::WidgetTreeDeltas {
                    window, deltas: delta.clone(), tree_revision: 2,
                }), 0, &mut sink).await;
        }
        session.apply(Message::Event(TargetEvent::FrameRecord(incular_devtools_protocol::FrameRecordEvent {
                window,
                frame: 2,
                timings: Default::default(),
                budget_us: None,
                over_budget: false,
                draw_calls: 0,
                instances: 0,
                upload_bytes: 0,
                pipelines_created: 0,
                draw_breakdown: Default::default(),
                draw_sources: Vec::new(),
            })), 0, &mut sink).await;
        assert_eq!(session.next_request_id(), 2, "a replaced root must request exactly one repair");
        assert!(matches!(*session.pending_request(1).unwrap(), RequestMethod::GetWidgetTree { window: requested } if requested == window));
        {
            let state = model.lock().unwrap();
            assert_eq!(state.selected_node(), None);
            assert!(!state.nodes.contains_key(&old_leaf));
            assert!(state.tree_resync_pending);
        }
        session.apply(Message::Response {
                request_id: 1,
                payload: Ok(ResponsePayload::WidgetTree { deltas: vec![snapshot], tree_revision: 2 }),
            }, 0, &mut sink).await;
        let state = model.lock().unwrap();
        assert_eq!(state.selected_node(), Some(new_root));
        assert_eq!(state.rows.first().map(|row| row.id), Some(new_root));
        assert!(!state.tree_resync_pending);
    });
}

#[test]
fn repaired_tree_refreshes_only_the_live_inspector_selection() {
    // Start with details produced by a mounted target, not invented JSON.
    let (window, root, nodes, child_details, root_details) = {
        let mut app = Application::new(|_| {
            Column::new([Text::new("Retired child").text_direction(TextDirection::Ltr)]).into()
        })
        .unwrap();
        let window = app.primary_window();
        app.run_window_frame_at(
            window,
            Constraints::tight(Size::new(200., 100.)),
            Instant::now(),
        )
        .unwrap();
        let window = DevWindowId::new(
            u64::from(window.index()) + 1,
            u64::from(window.generation()),
        );
        let TreeDelta::Snapshot { root, nodes, .. } =
            app.devtools_widget_tree(window).unwrap().pop().unwrap()
        else {
            panic!("the mounted target must return a complete snapshot")
        };
        let child = nodes
            .iter()
            .find(|node| node.label.as_deref() == Some("Retired child"))
            .expect("mounted text");
        let child_details = app.devtools_node_details(child.id).unwrap();
        let root_details = app.devtools_node_details(root.id).unwrap();
        (window, root, nodes, child_details, root_details)
    };
    let child = child_details.id;
    let root_id = root.id;
    let snapshot = |include_child: bool, truncated: bool| {
        let mut root = root.clone();
        if !include_child && !truncated {
            root.child_ids.clear();
        }
        TreeDelta::Snapshot {
            window,
            root,
            nodes: if include_child {
                nodes.clone()
            } else {
                Vec::new()
            },
            truncated,
        }
    };

    let mut state = InspectorModel::default();
    state.apply_tree(1, [snapshot(true, false)]);
    assert!(state.select_node(child));
    let model = Arc::new(ModelCell::new(state));
    let updates = Arc::new(tokio::sync::Notify::new());

    tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(async {
        let mut sink = futures_util::sink::drain();
                let mut session = ProtocolSession::new(model.clone(), updates.clone());
        macro_rules! request {
            ($body:expr) => {{
                let id = session.next_request_id();
                assert!(session.request(&mut sink, $body).await);
                id
            }};
        }
        macro_rules! reply {
            ($id:expr, $payload:expr) => {
                session.apply(Message::Response { request_id: $id, payload: $payload }, 0, &mut sink).await
            };
        }
        macro_rules! tree_reply {
            ($revision:expr, $include_child:expr, $truncated:expr) => {{
                let id = request!(RequestMethod::GetWidgetTree { window });
                reply!(id, Ok(ResponsePayload::WidgetTree {
                    deltas: vec![snapshot($include_child, $truncated)],
                    tree_revision: $revision,
                }));
            }};
        }
        let selected = request!(RequestMethod::GetNodeDetails { id: child });
        reply!(selected, Ok(ResponsePayload::NodeDetails(Box::new(child_details.clone()))));

        tree_reply!(2, true, false);
        assert_eq!(model.lock().unwrap().details, Some(child_details.clone()));
        let refresh = session.next_request_id() - 1;
        assert!(matches!(*session.pending_request(refresh).unwrap(), RequestMethod::GetNodeDetails { id } if id == child));
        reply!(refresh, Ok(ResponsePayload::NodeDetails(Box::new(child_details.clone()))));

        // Omission from a truncated snapshot does not establish removal.
        tree_reply!(3, false, true);
        {
            let state = model.lock().unwrap();
            assert_eq!(state.selected, Some(child));
            assert_eq!(state.details, Some(child_details.clone()));
        }
        let obsolete = session.next_request_id() - 1;
        assert!(matches!(*session.pending_request(obsolete).unwrap(), RequestMethod::GetNodeDetails { id } if id == child));
        let late_success = request!(RequestMethod::GetNodeDetails { id: child });

        tree_reply!(4, false, false);
        {
            let state = model.lock().unwrap();
            assert_eq!(state.selected, Some(root_id));
            assert!(state.details.is_none());
        }
        let live = session.next_request_id() - 1;
        assert!(matches!(*session.pending_request(live).unwrap(), RequestMethod::GetNodeDetails { id } if id == root_id));
        reply!(live, Ok(ResponsePayload::NodeDetails(Box::new(root_details.clone()))));
        reply!(late_success, Ok(ResponsePayload::NodeDetails(Box::new(child_details))));
        reply!(obsolete, Err(ErrorCode::StaleId));
        {
            let state = model.lock().unwrap();
            assert_eq!(state.details, Some(root_details.clone()));
            assert!(state.error.is_none());
        }

        let before = session.next_request_id();
        tree_reply!(2, true, false);
        assert_eq!(session.next_request_id(), before + 1, "an older snapshot does not reschedule details");
        assert_eq!(model.lock().unwrap().selected, Some(root_id));

        // Concurrent detail requests may complete out of order even
        // when sent for the same still-mounted widget.
        let older = request!(RequestMethod::GetNodeDetails { id: root_id });
        let older_failure = request!(RequestMethod::GetNodeDetails { id: root_id });
        let newer = request!(RequestMethod::GetNodeDetails { id: root_id });
        let mut fresh = root_details.clone();
        fresh.state.builds += 1;
        reply!(newer, Ok(ResponsePayload::NodeDetails(Box::new(fresh.clone()))));
        reply!(older, Ok(ResponsePayload::NodeDetails(Box::new(root_details))));
        reply!(older_failure, Err(ErrorCode::StaleId));
        {
            let state = model.lock().unwrap();
            assert_eq!(state.selected, Some(root_id));
            assert_eq!(state.details, Some(fresh));
            assert!(state.error.is_none());
        }

        let current = request!(RequestMethod::GetNodeDetails { id: root_id });
        reply!(current, Err(ErrorCode::StaleId));
        let state = model.lock().unwrap();
        assert!(state.selected.is_none());
        assert!(state.details.is_none());
        assert!(!state.nodes.contains_key(&root_id));
    });
}
