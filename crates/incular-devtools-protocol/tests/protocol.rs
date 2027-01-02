use incular_devtools_protocol::*;

#[test]
fn widget_token_preserves_the_full_tree_and_local_address_on_the_wire() {
    let tree = u64::MAX - 23;
    let slot = u32::MAX - 5;
    let generation = u32::MAX - 11;
    let id = DevWidgetId::from_retained_tree(tree, slot, generation);
    let content = serde_json::to_value(id).unwrap();
    let fields = content.as_object().unwrap();
    assert_eq!(fields.len(), 2);
    assert!(fields["index"].is_u64() && fields["generation"].is_u64());
    let decoded: DevWidgetId = serde_json::from_value(content).unwrap();
    assert_eq!(decoded.retained_tree_parts(), (tree, slot, generation));
    assert_eq!(decoded.arena_slot(), slot);
    assert_eq!(DevWidgetId::new(17, 3).arena_slot(), 17);
    assert_ne!(
        id,
        DevWidgetId::from_retained_tree(tree - (1 << 32), slot, generation)
    );
    assert_ne!(
        id,
        DevWidgetId::from_retained_tree(tree, slot, generation - 1)
    );
}

#[test]
fn unbounded_constraints_round_trip_and_decode_existing_target_json() {
    let constraints = DebugValue::Constraints {
        min_width: 0.,
        max_width: 176.,
        min_height: 0.,
        max_height: f32::INFINITY,
    };
    let encoded = serde_json::to_string(&constraints).unwrap();
    assert!(encoded.contains("\"max_height\":null"));
    assert_eq!(
        serde_json::from_str::<DebugValue>(&encoded).unwrap(),
        constraints
    );
    let legacy =
        r#"{"constraints":{"min_width":0.0,"max_width":null,"min_height":0.0,"max_height":null}}"#;
    assert_eq!(
        serde_json::from_str::<DebugValue>(legacy).unwrap(),
        DebugValue::Constraints {
            min_width: 0.,
            max_width: f32::INFINITY,
            min_height: 0.,
            max_height: f32::INFINITY,
        }
    );
    let finite = r#"{"constraints":{"min_width":0.0,"max_width":176.0,"min_height":0.0,"max_height":720.0}}"#;
    let parsed: DebugValue = serde_json::from_str(finite).unwrap();
    assert_eq!(serde_json::to_string(&parsed).unwrap(), finite);
}

#[test]
fn hello_round_trips_and_validates() {
    let hello = Hello {
        protocol_version: PROTOCOL_VERSION,
        devtools_version: DEVTOOLS_VERSION.to_owned(),
        kind: PeerKind::Devtools,
        auth_token: "tok".into(),
        take_over: false,
    };
    let json = serde_json::to_string(&hello).unwrap();
    let parsed: Hello = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed, hello);
    assert_eq!(
        check_hello(&parsed, PeerKind::Devtools, Some("tok")),
        Ok(())
    );
}

#[test]
fn wrong_version_rejected() {
    let hello = Hello {
        protocol_version: PROTOCOL_VERSION + 1,
        devtools_version: "x".into(),
        kind: PeerKind::Devtools,
        auth_token: "t".into(),
        take_over: false,
    };
    assert_eq!(
        check_hello(&hello, PeerKind::Devtools, None),
        Err(ErrorCode::ProtocolVersionMismatch)
    );
}

#[test]
fn previous_additive_protocol_version_remains_compatible() {
    let hello = Hello {
        protocol_version: MIN_SUPPORTED_PROTOCOL_VERSION,
        devtools_version: "older-ui".into(),
        kind: PeerKind::Devtools,
        auth_token: "t".into(),
        take_over: false,
    };
    assert_eq!(check_hello(&hello, PeerKind::Devtools, Some("t")), Ok(()));
}

#[test]
fn wrong_token_rejected() {
    let hello = Hello {
        protocol_version: PROTOCOL_VERSION,
        devtools_version: "x".into(),
        kind: PeerKind::Devtools,
        auth_token: "bad".into(),
        take_over: false,
    };
    assert_eq!(
        check_hello(&hello, PeerKind::Devtools, Some("good")),
        Err(ErrorCode::Unauthorized)
    );
}

#[test]
fn request_response_round_trip() {
    let message = Message::Request {
        request_id: 7,
        body: RequestMethod::HighlightNode {
            window: DevWindowId::new(1, 2),
            id: Some(DevWidgetId::new(3, 4)),
        },
    };
    let json = serde_json::to_string(&message).unwrap();
    let parsed: Message = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed, message);

    let response = Message::Response {
        request_id: 7,
        payload: Err(ErrorCode::StaleId),
    };
    let json = serde_json::to_string(&response).unwrap();
    assert!(json.contains("stale_id"));
    assert_eq!(serde_json::from_str::<Message>(&json).unwrap(), response);
}

#[test]
fn signal_responses_round_trip_with_empty_and_populated_lists() {
    let signal = SignalSummary {
        id: DevSignalId::new(7, 3),
        name: Some("counter".into()),
        type_name: "i64".into(),
        generation: 2,
        write_count: 4,
        subscriber_count: 1,
        last_write_summary: Some("1 → 2".into()),
        editable: true,
    };
    let subscriber = SignalSubscriber {
        signal: signal.id,
        element: DevWidgetId::new(11, 5),
        path: "Column > Text".into(),
    };
    let responses = [
        ResponsePayload::Signals {
            signals: Vec::new(),
        },
        ResponsePayload::Signals {
            signals: vec![signal.clone()],
        },
        ResponsePayload::SignalSubscribers {
            subscribers: Vec::new(),
        },
        ResponsePayload::SignalSubscribers {
            subscribers: vec![subscriber],
        },
    ];

    for (index, payload) in responses.into_iter().enumerate() {
        let message = Message::Response {
            request_id: index as u64 + 1,
            payload: Ok(payload),
        };
        let encoded = serde_json::to_string(&message)
            .expect("internally tagged signal responses must serialize");
        assert_eq!(
            serde_json::from_str::<Message>(&encoded).expect("signal response must deserialize"),
            message
        );
    }
}

#[test]
fn malformed_message_rejected() {
    let result = serde_json::from_str::<Message>(r#"{"type":"nonsense"}"#);
    assert!(result.is_err());
}

#[test]
fn deep_trace_round_trip_preserves_hierarchy_and_drop_state() {
    let message = Message::Event(TargetEvent::DeepTrace(DeepFrameTrace {
        window: DevWindowId::new(2, 1),
        frame: 9,
        events: vec![
            TraceEvent {
                node: DevWidgetId::new(1, 0),
                phase: TracePhase::Layout,
                parent: None,
                start_us: 4,
                duration_us: 20,
            },
            TraceEvent {
                node: DevWidgetId::new(2, 0),
                phase: TracePhase::Layout,
                parent: Some(0),
                start_us: 6,
                duration_us: 8,
            },
        ],
        truncated: true,
        dropped_events: 3,
    }));
    let encoded = serde_json::to_string(&message).unwrap();
    assert_eq!(serde_json::from_str::<Message>(&encoded).unwrap(), message);
}

#[test]
fn tree_delta_round_trip() {
    let delta = TreeDelta::Snapshot {
        window: DevWindowId::new(0, 1),
        root: Box::new(WidgetNode {
            id: DevWidgetId::new(0, 1),
            parent: None,
            type_name: "Column".into(),
            key: None,
            label: None,
            child_ids: vec![DevWidgetId::new(1, 1)],
            revision: 3,
        }),
        nodes: Vec::new(),
        truncated: false,
    };
    let json = serde_json::to_string(&delta).unwrap();
    assert_eq!(serde_json::from_str::<TreeDelta>(&json).unwrap(), delta);
}

#[test]
fn opaque_ids_hide_raw_values_and_detect_generations() {
    let a = DevWidgetId::new(5, 9);
    let b = DevWidgetId::new(5, 10);
    assert_ne!(a, b, "generation distinguishes reused slots");
    let text = a.to_string();
    assert!(text.contains("5") && text.contains("9"));
}

#[test]
fn protocol_three_requests_and_responses_round_trip() {
    let window = DevWindowId::new(1, 0);
    let requests = [
        RequestMethod::GetRuntimeDiagnostics { window },
        RequestMethod::GetSemanticsTree { window },
        RequestMethod::GetLayerTree { window },
        RequestMethod::GetWorkCounts { window, limit: 50 },
        RequestMethod::HighlightRect {
            window,
            rect: Some([1., 2., 3., 4.]),
        },
        RequestMethod::HighlightRect { window, rect: None },
    ];
    for body in requests {
        let message = Message::Request {
            request_id: 7,
            body: body.clone(),
        };
        let json = serde_json::to_string(&message).unwrap();
        assert_eq!(serde_json::from_str::<Message>(&json).unwrap(), message);
    }
    let payloads = [
        ResponsePayload::RuntimeDiagnostics(Box::new(RuntimeDiagnosticsWire {
            text: TextCacheCounters {
                cache_hits: 3,
                shapes_reused: 9,
                ..Default::default()
            },
            ..Default::default()
        })),
        ResponsePayload::SemanticsTree {
            window,
            nodes: vec![SemanticsNodeWire {
                id: 4,
                parent: Some(1),
                children: vec![5],
                role: "Button".into(),
                label: Some("OK".into()),
                bounds: [0., 0., 10., 10.],
                flags: vec!["enabled".into()],
                actions: vec!["Activate".into()],
                ..Default::default()
            }],
            truncated: false,
        },
        ResponsePayload::LayerTree {
            window,
            layers: vec![LayerNodeWire {
                id: 1,
                kind: "Picture".into(),
                summary: "3 commands".into(),
                bounds: Some([0., 0., 5., 5.]),
                ..Default::default()
            }],
            truncated: true,
        },
        ResponsePayload::WorkCounts {
            window,
            entries: vec![WorkCountEntry {
                id: DevWidgetId::new(2, 1),
                type_name: "Text".into(),
                builds: 5,
                layouts: 4,
                paints: 3,
                semantics: 2,
                composites: 1,
            }],
        },
    ];
    for payload in payloads {
        let message = Message::Response {
            request_id: 7,
            payload: Ok(payload),
        };
        let json = serde_json::to_string(&message).unwrap();
        assert_eq!(serde_json::from_str::<Message>(&json).unwrap(), message);
    }
}

#[test]
fn older_peers_decode_without_new_fields() {
    let hello: Hello = serde_json::from_str(
        r#"{"protocol_version":2,"devtools_version":"x","kind":"devtools","auth_token":"t"}"#,
    )
    .unwrap();
    assert!(!hello.take_over);
    let diagnostics: RuntimeDiagnosticsWire =
        serde_json::from_str(r#"{"text":{"cache_hits":2}}"#).unwrap();
    assert_eq!(diagnostics.text.cache_hits, 2);
    assert_eq!(diagnostics.widgets, WidgetPipelineCounters::default());
    let rejection = Message::Rejection {
        code: ErrorCode::SessionBusy,
        message: "busy".into(),
    };
    let json = serde_json::to_string(&rejection).unwrap();
    assert!(json.contains("session_busy"));
    assert_eq!(serde_json::from_str::<Message>(&json).unwrap(), rejection);
}

#[test]
fn protocol_four_property_editor_metadata_round_trips() {
    let property = DebugProperty {
        name: "mainAxisAlignment".into(),
        value: DebugValue::Enum("Start".into()),
        overridden: true,
        editable: true,
        options: vec!["Start".into(), "End".into()],
        min: Some(0.),
        max: Some(12.5),
        step: Some(0.5),
    };
    let json = serde_json::to_string(&property).unwrap();
    assert_eq!(
        serde_json::from_str::<DebugProperty>(&json).unwrap(),
        property
    );
    let option = serde_json::to_string(&DebugOption::PerformanceOverlay).unwrap();
    assert_eq!(option, "\"performance_overlay\"");
    assert_eq!(
        serde_json::from_str::<DebugOption>(&option).unwrap(),
        DebugOption::PerformanceOverlay
    );
}

#[test]
fn protocol_three_property_decodes_with_editor_defaults() {
    let property: DebugProperty = serde_json::from_str(
        r#"{"name":"opacity","value":{"float":0.5},"overridden":false,"editable":true}"#,
    )
    .unwrap();
    assert!(property.editable);
    assert!(property.options.is_empty());
    assert_eq!(
        (property.min, property.max, property.step),
        (None, None, None)
    );
    let plain = serde_json::to_string(&property).unwrap();
    assert!(!plain.contains("options") && !plain.contains("min"));
    let hello: Hello = serde_json::from_str(
        r#"{"protocol_version":3,"devtools_version":"x","kind":"devtools","auth_token":"t"}"#,
    )
    .unwrap();
    assert_eq!(hello.protocol_version, 3);
    assert!((MIN_SUPPORTED_PROTOCOL_VERSION..=PROTOCOL_VERSION).contains(&hello.protocol_version));
}

#[test]
fn scalar_and_mode_responses_serialize_inside_the_tagged_envelope() {
    // Internally tagged enums cannot carry a bare number or unit-enum
    // string; these replies used to fail to serialize on the target.
    for payload in [
        ResponsePayload::AnimationSpeedSet(0.25),
        ResponsePayload::ProfilerModeSet(DevtoolsProfilerMode::Deep),
    ] {
        let message = Message::Response {
            request_id: 7,
            payload: Ok(payload),
        };
        let encoded = serde_json::to_string(&message).expect("serializes");
        assert_eq!(serde_json::from_str::<Message>(&encoded).unwrap(), message);
    }
    let encoded = serde_json::to_string(&ResponsePayload::AnimationSpeedSet(2.)).unwrap();
    assert_eq!(encoded, r#"{"result":"animation_speed_set","scale":2.0}"#);
    let encoded = serde_json::to_string(&ResponsePayload::ProfilerModeSet(
        DevtoolsProfilerMode::Basic,
    ))
    .unwrap();
    assert_eq!(encoded, r#"{"result":"profiler_mode_set","mode":"basic"}"#);
}

#[test]
fn memory_snapshot_adds_process_totals_and_owners_compatibly() {
    // What a target built before memory breakdowns sends.
    let legacy: MemorySnapshot = serde_json::from_str(
        &serde_json::json!({
            "label": "manual",
            "counts": ResourceCounts { elements: 3, ..ResourceCounts::default() },
        })
        .to_string(),
    )
    .unwrap();
    assert_eq!(legacy.counts.elements, 3);
    assert_eq!(legacy.process, ProcessMemory::default());
    assert!(legacy.buckets.is_empty());

    // A snapshot with nothing to attribute stays the size it was.
    let encoded = serde_json::to_value(&legacy).unwrap();
    assert!(encoded.get("buckets").is_none(), "{encoded}");

    let snapshot = MemorySnapshot {
        label: "A".into(),
        counts: ResourceCounts::default(),
        process: ProcessMemory {
            private_bytes: 400 << 20,
            resident_bytes: 380 << 20,
            peak_resident_bytes: 410 << 20,
            heap_live_bytes: Some(50 << 20),
            heap_peak_bytes: Some(70 << 20),
            heap_live_allocations: Some(81_000),
            gpu_allocated_bytes: Some(60 << 20),
            gpu_reserved_bytes: None,
            gpu_blocks: 17,
        },
        buckets: vec![MemoryBucket {
            group: memory_groups::RENDERER.into(),
            name: "Image textures".into(),
            bytes: 22 << 20,
            count: 15,
        }],
    };
    let decoded: MemorySnapshot =
        serde_json::from_str(&serde_json::to_string(&snapshot).unwrap()).unwrap();
    assert_eq!(decoded, snapshot);

    // A newer target may report process fields this build does not know.
    let partial: ProcessMemory =
        serde_json::from_str(r#"{"private_bytes": 7, "future_field": 1}"#).unwrap();
    assert_eq!(partial.private_bytes, 7);
    assert_eq!(partial.heap_live_bytes, None);
}

#[test]
fn hierarchy_requests_and_payloads_round_trip() {
    assert_eq!(PROTOCOL_VERSION, 6);
    let window = DevWindowId::new(1, 1);
    let node = InspectorNode {
        id: DevWidgetId::new(4, 2),
        type_name: "Text".into(),
        key: None,
        label: Some("b".into()),
    };
    for (body, result, method_name, result_name) in [
        (
            RequestMethod::GetParentChain {
                window,
                id: node.id,
            },
            ResponsePayload::ParentChain {
                path: vec![InspectorPathNode {
                    node: node.clone(),
                    children: Vec::new(),
                    child_index: None,
                }],
            },
            "get_parent_chain",
            "parent_chain",
        ),
        (
            RequestMethod::GetChildren {
                window,
                id: node.id,
            },
            ResponsePayload::Children {
                nodes: vec![node.clone()],
            },
            "get_children",
            "children",
        ),
    ] {
        for (message, wire_name) in [
            (
                Message::Request {
                    request_id: 65,
                    body,
                },
                method_name,
            ),
            (
                Message::Response {
                    request_id: 65,
                    payload: Ok(result),
                },
                result_name,
            ),
        ] {
            let json = serde_json::to_string(&message).unwrap();
            assert!(json.contains(&format!("\"{wire_name}\"")), "{json}");
            assert_eq!(serde_json::from_str::<Message>(&json).unwrap(), message);
        }
    }
}

#[test]
fn layout_flex_parent_data_is_optional_and_round_trips() {
    let mut layout = LayoutInspection {
        node: DevWidgetId::new(7, 2),
        parent: Some(DevWidgetId::new(3, 1)),
        incoming_constraints: None,
        resolved_size: [14., 14.],
        local_offset: [12., 4.],
        local_transform: [1., 0., 0., 1., 12., 4.],
        world_transform: [1., 0., 0., 1., 12., 4.],
        world_bounds: [12., 4., 14., 14.],
        content_bounds: [0., 0., 14., 14.],
        padding: None,
        clip: None,
        baseline: None,
        parent_flex: None,
        details: LayoutDetails::Box,
    };
    let ordinary = serde_json::to_value(&layout).unwrap();
    assert!(ordinary.get("parent_flex").is_none());
    assert_eq!(
        serde_json::from_value::<LayoutInspection>(ordinary).unwrap(),
        layout
    );

    layout.parent_flex = Some(FlexParentData {
        factor: 1,
        fit: FlexParentFit::Loose,
    });
    let flexible = serde_json::to_value(&layout).unwrap();
    assert_eq!(
        flexible["parent_flex"],
        serde_json::json!({"factor": 1, "fit": "loose"})
    );
    assert_eq!(
        serde_json::from_value::<LayoutInspection>(flexible).unwrap(),
        layout
    );
}

#[test]
fn frame_records_without_a_draw_breakdown_decode_as_zero() {
    let event = FrameRecordEvent {
        window: DevWindowId::new(1, 0),
        frame: 7,
        timings: FrameTimingsWire {
            event_processing: 0,
            runtime_messages: 0,
            build: 0,
            layout: 0,
            composite: 0,
            semantics: 0,
            paint: 0,
            cpu_total: 0,
            prepare: 0,
            encode: 0,
            submit: 0,
            gpu_us: None,
        },
        budget_us: None,
        over_budget: false,
        draw_calls: 12,
        instances: 40,
        upload_bytes: 0,
        pipelines_created: 0,
        draw_breakdown: DrawBreakdownWire {
            text: 3,
            rounded_rects: 9,
            glyph_instances: 30,
            ..DrawBreakdownWire::default()
        },
        draw_sources: vec![
            DrawSourceWire {
                widget: Some(DevWidgetId::new(17, 3)),
                draws: 5,
            },
            DrawSourceWire {
                widget: None,
                draws: 2,
            },
        ],
    };
    let mut json = serde_json::to_value(&event).unwrap();
    let decoded: FrameRecordEvent = serde_json::from_value(json.clone()).unwrap();
    assert_eq!(decoded, event);
    assert_eq!(decoded.draw_breakdown.total(), 12);
    // A target built before the breakdown existed sends none.
    json.as_object_mut().unwrap().remove("draw_breakdown");
    json.as_object_mut().unwrap().remove("draw_sources");
    let older: FrameRecordEvent = serde_json::from_value(json).unwrap();
    assert_eq!(older.draw_breakdown, DrawBreakdownWire::default());
    assert!(older.draw_sources.is_empty());
}

#[test]
fn relay_envelope_preserves_text_and_rejects_invalid_frames() {
    use relay::{Frame, Kind};
    let body = "{\"private\":\"a💻\\n\"}";
    let bytes = Frame::encode(Kind::Text, 7, body);
    let frame = Frame::decode(&bytes, body.len()).unwrap();
    assert_eq!(
        (frame.kind, frame.client, frame.text),
        (Kind::Text, 7, body)
    );
    assert!(Frame::decode(&bytes, body.len() - 1).is_none());
    for bad in [
        vec![],
        vec![2, 0, 0, 0],
        Frame::encode(Kind::Text, 0, body),
        Frame::encode(Kind::Open, 7, body),
        Frame::encode(Kind::Close, 7, body),
        vec![2, 0, 0, 0, 7, 0xff],
        vec![4, 0, 0, 0, 7],
    ] {
        assert!(Frame::decode(&bad, 1024).is_none());
    }
    for kind in [Kind::Open, Kind::Close] {
        assert_eq!(
            Frame::decode(&Frame::encode(kind, 1, ""), 0).unwrap().kind,
            kind
        );
    }
}

#[test]
fn mobile_readiness_never_uses_remote_pid_or_accepts_a_stale_nonce() {
    use mobile::{LEASE_VERSION, LaunchRequest, LeaseHello, Ready};
    let launch = LaunchRequest {
        host_pid: 12345,
        nonce: "1234567890abcdef1234567890abcdef".into(),
        auth_token: "abcdef1234567890abcdef1234567890".into(),
    };
    assert!(launch.valid());
    let mut ready = Ready {
        nonce: launch.nonce.clone(),
        port: 1234,
    };
    assert!(ready.matches(&launch));
    assert!(
        !serde_json::to_string(&ready)
            .unwrap()
            .contains(&launch.auth_token)
    );
    ready.port = 0;
    assert!(!ready.matches(&launch));
    ready.port = 1234;
    ready.nonce = "00000000000000000000000000000000".into();
    assert!(!ready.matches(&launch));
    let mut lease = LeaseHello {
        mobile_lease: LEASE_VERSION,
        auth_token: launch.auth_token.clone(),
    };
    assert!(lease.matches(&launch.auth_token));
    lease.mobile_lease += 1;
    assert!(!lease.matches(&launch.auth_token));
}
