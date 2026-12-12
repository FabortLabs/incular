use std::{
    collections::BTreeSet,
    future::Future,
    pin::pin,
    task::{Context, Poll, Waker},
};

use incular_config::TextDirection;
use incular_core::{Offset, Rect, Size};
use incular_platform::{
    AndroidViewCreateRequest, AndroidViewCreation, AndroidViewCreationError,
    AndroidViewCreationMode, FlutterAndroidViewCreation, FlutterPlatformMessenger,
    PlatformViewCommand, PlatformViewId,
    message_codecs::{
        MessageValue, MethodCall, MethodCodecError, PlatformException, StandardMethodCodec,
    },
};

type WireCall = (&'static str, MethodCall<MessageValue>);

struct Messenger {
    calls: Vec<WireCall>,
    installed: BTreeSet<i64>,
    allow_texture_layer_mode: bool,
    reply: Option<MessageValue>,
    missing: bool,
    resize_reply: Option<MessageValue>,
    unregistered: Option<&'static str>,
}

impl Default for Messenger {
    fn default() -> Self {
        Self {
            calls: Vec::new(),
            installed: BTreeSet::new(),
            allow_texture_layer_mode: true,
            reply: None,
            missing: false,
            resize_reply: None,
            unregistered: None,
        }
    }
}

fn get<'a>(value: &'a MessageValue, name: &str) -> Option<&'a MessageValue> {
    let MessageValue::Map(entries) = value else {
        panic!("expected method map")
    };
    entries.iter().find_map(|(key, value)| {
        if matches!(key, MessageValue::String(key) if key == name) {
            Some(value)
        } else {
            None
        }
    })
}

impl FlutterPlatformMessenger for &mut Messenger {
    type Error = &'static str;

    async fn send_platform_message(
        &mut self,
        channel: &'static str,
        payload: Option<Vec<u8>>,
    ) -> Result<Option<Vec<u8>>, Self::Error> {
        let call =
            StandardMethodCodec::decode_method_call(&payload.expect("create request")).unwrap();
        let map = &call.arguments;
        let Some(MessageValue::Int(id)) = get(map, "id") else {
            panic!("missing ID")
        };
        match call.method.as_str() {
            "offset" => assert!(
                self.installed.contains(id),
                "offset before creation or after disposal"
            ),
            "setDirection" => {
                assert!(self.installed.contains(id), "direction for an unknown view");
                assert!(matches!(
                    get(map, "direction"),
                    Some(MessageValue::Int(0 | 1))
                ));
            }
            "dispose" => assert!(self.installed.remove(id), "disposing an unknown view"),
            "resize" => {
                assert!(
                    self.installed.contains(id),
                    "resize before creation or after disposal"
                );
                let reply = self.resize_reply.clone().unwrap_or_else(|| {
                    MessageValue::Map(vec![
                        (
                            MessageValue::String("width".into()),
                            get(map, "width").unwrap().clone(),
                        ),
                        (
                            MessageValue::String("height".into()),
                            get(map, "height").unwrap().clone(),
                        ),
                    ])
                });
                self.calls.push((channel, call));
                return Ok(Some(
                    StandardMethodCodec::encode_success_envelope(&reply).unwrap(),
                ));
            }
            "create" => {}
            method => panic!("unexpected method {method}"),
        }
        if call.method != "create" {
            self.calls.push((channel, call));
            return Ok(Some(
                StandardMethodCodec::encode_success_envelope(&MessageValue::Null).unwrap(),
            ));
        }
        if self.unregistered.is_some_and(|expected| {
            matches!(get(map, "viewType"), Some(MessageValue::String(view_type)) if view_type == expected)
        }) {
            self.calls.push((channel, call));
            return Ok(Some(StandardMethodCodec::encode_error_envelope(&PlatformException {
                code: "unregistered_view_type".into(),
                message: Some("no factory for web".into()),
                details: MessageValue::Null,
                stacktrace: None,
            }).unwrap()));
        }
        let hybrid = get(map, "hybrid") == Some(&MessageValue::Bool(true))
            || (!self.allow_texture_layer_mode
                && get(map, "hybridFallback") == Some(&MessageValue::Bool(true)));
        let response = self.reply.clone().unwrap_or_else(|| {
            if hybrid {
                MessageValue::Null
            } else {
                MessageValue::Int(1000 + id)
            }
        });
        if !self.missing {
            self.installed.insert(*id);
        }
        self.calls.push((channel, call));
        Ok((!self.missing)
            .then(|| StandardMethodCodec::encode_success_envelope(&response).unwrap()))
    }
}

fn run<T>(future: impl Future<Output = T>) -> T {
    match pin!(future)
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("fixture uses an immediate messenger"),
    }
}

fn request(
    id: u64,
    width: f32,
    height: f32,
    direction: TextDirection,
) -> AndroidViewCreateRequest<'static> {
    AndroidViewCreateRequest {
        id: PlatformViewId(id),
        view_type: "webview",
        direction,
        size: Some(Size::new(width, height)),
        position: None,
        params: None,
    }
}

fn create(
    host: &mut Messenger,
    mode: AndroidViewCreationMode,
    request: AndroidViewCreateRequest<'_>,
) -> Result<AndroidViewCreation, AndroidViewCreationError<&'static str>> {
    run(FlutterAndroidViewCreation::new(host).create(mode, request))
}

#[test]
fn texture_default_and_virtual_display_fallback_do_not_require_view_composition() {
    let mut host = Messenger::default();
    for (id, available) in [(0, true), (1, false)] {
        host.allow_texture_layer_mode = available;
        let content = create(
            &mut host,
            AndroidViewCreationMode::TextureOrVirtualDisplay,
            request(id, 100., 100., TextDirection::Ltr),
        )
        .unwrap();
        host.allow_texture_layer_mode = !available;
        assert_eq!(content, AndroidViewCreation::Texture(1000 + id as i64));
        assert!(!content.requires_view_composition());
        let (channel, call) = host.calls.last().unwrap();
        assert_eq!(*channel, "flutter/platform_views");
        assert_eq!(
            get(&call.arguments, "width"),
            Some(&MessageValue::Float(100.))
        );
        assert_eq!(
            get(&call.arguments, "height"),
            Some(&MessageValue::Float(100.))
        );
        assert_eq!(
            get(&call.arguments, "direction"),
            Some(&MessageValue::Int(0))
        );
        for key in ["hybrid", "hybridFallback", "left", "top", "params"] {
            assert_eq!(get(&call.arguments, key), None, "{key}");
        }
    }
    assert_eq!(host.calls.len(), 2);
}

#[test]
fn surface_only_uses_hybrid_composition_when_the_reply_falls_back() {
    let mut host = Messenger::default();
    for (id, available) in [(0, true), (1, false)] {
        host.allow_texture_layer_mode = available;
        let content = create(
            &mut host,
            AndroidViewCreationMode::TextureOrHybrid,
            request(id, 200., 300., TextDirection::Rtl),
        )
        .unwrap();
        host.allow_texture_layer_mode = !available;
        assert_eq!(
            content,
            if available {
                AndroidViewCreation::Texture(1000)
            } else {
                AndroidViewCreation::Hybrid
            }
        );
        assert_eq!(content.requires_view_composition(), !available);
        let (channel, call) = host.calls.last().unwrap();
        assert_eq!(*channel, "flutter/platform_views");
        assert_eq!(
            get(&call.arguments, "width"),
            Some(&MessageValue::Float(200.))
        );
        assert_eq!(
            get(&call.arguments, "height"),
            Some(&MessageValue::Float(300.))
        );
        assert_eq!(
            get(&call.arguments, "direction"),
            Some(&MessageValue::Int(1))
        );
        assert_eq!(
            get(&call.arguments, "hybridFallback"),
            Some(&MessageValue::Bool(true))
        );
        assert_eq!(get(&call.arguments, "hybrid"), None);
    }
    assert_eq!(host.calls.len(), 2);
}

#[test]
fn hybrid_only_uses_the_native_view_and_omits_size_from_create() {
    let mut host = Messenger::default();
    let request = AndroidViewCreateRequest {
        position: Some(Offset::new(7., 9.)),
        params: Some(&[1, 2, 3]),
        ..request(42, 100., 200., TextDirection::Rtl)
    };
    let content = create(&mut host, AndroidViewCreationMode::Hybrid, request).unwrap();
    assert!(content.requires_view_composition());
    let (channel, call) = host.calls.pop().unwrap();
    assert_eq!(channel, "flutter/platform_views");
    let map = &call.arguments;
    assert_eq!(
        get(map, "viewType"),
        Some(&MessageValue::String("webview".into()))
    );
    assert_eq!(get(map, "hybrid"), Some(&MessageValue::Bool(true)));
    assert_eq!(get(map, "left"), Some(&MessageValue::Float(7.)));
    assert_eq!(get(map, "top"), Some(&MessageValue::Float(9.)));
    assert_eq!(
        get(map, "params"),
        Some(&MessageValue::Bytes(vec![1, 2, 3]))
    );
    assert_eq!(get(map, "width"), None);
    assert_eq!(get(map, "height"), None);
    assert_eq!(get(map, "hybridFallback"), None);
}

#[test]
fn real_runtime_create_adapts_geometry_and_ignores_noncreate_commands() {
    let mut host = Messenger::default();
    let mode = AndroidViewCreationMode::TextureOrHybrid;
    let id = PlatformViewId(17);
    let mut adapter = FlutterAndroidViewCreation::new(&mut host);
    let command = PlatformViewCommand::Create {
        id,
        view_type: "widget-factory".into(),
        creation_params: vec![11, 22],
        layout_direction: TextDirection::Ltr,
        initial_layout: Some(Rect::from_origin_size(
            Offset::new(5., -3.),
            Size::new(12., 24.),
        )),
    };
    assert_eq!(
        run(adapter.dispatch_creation(mode, &command)).unwrap(),
        Some(AndroidViewCreation::Texture(1017))
    );
    assert_eq!(
        run(adapter.dispatch_creation(mode, &PlatformViewCommand::Dispose { id })).unwrap(),
        None
    );
    assert_eq!(host.calls.len(), 1);
    let map = &host.calls[0].1.arguments;
    assert_eq!(get(map, "width"), Some(&MessageValue::Float(12.)));
    assert_eq!(get(map, "height"), Some(&MessageValue::Float(24.)));
    assert_eq!(get(map, "left"), Some(&MessageValue::Float(5.)));
    assert_eq!(get(map, "top"), Some(&MessageValue::Float(-3.)));
    assert_eq!(get(map, "params"), Some(&MessageValue::Bytes(vec![11, 22])));
}

#[test]
fn invalid_geometry_or_an_unsupported_reply_does_not_negotiate_another_renderer() {
    let mut host = Messenger::default();
    let mode = AndroidViewCreationMode::TextureOrVirtualDisplay;
    let invalid = AndroidViewCreateRequest {
        size: None,
        ..request(2, 1., 1., TextDirection::Ltr)
    };
    assert!(matches!(
        create(&mut host, mode, invalid),
        Err(AndroidViewCreationError::InvalidSize)
    ));
    assert!(host.calls.is_empty());

    host.reply = Some(MessageValue::Null);
    assert!(matches!(
        create(&mut host, mode, request(2, 1., 1., TextDirection::Ltr)),
        Err(AndroidViewCreationError::UnsupportedReply)
    ));
    assert_eq!(host.calls.len(), 1);

    host.missing = true;
    assert!(matches!(
        create(&mut host, mode, request(2, 1., 1., TextDirection::Ltr)),
        Err(AndroidViewCreationError::MissingPlugin(_))
    ));
    assert_eq!(host.calls.len(), 2);
}

#[test]
fn pair_of_creation_packets_matches_each_legacy_controller_contract() {
    use AndroidViewCreationMode::{Hybrid, TextureOrHybrid, TextureOrVirtualDisplay};
    for mode in [TextureOrVirtualDisplay, TextureOrHybrid, Hybrid] {
        let mut host = Messenger::default();
        for (id, w, h, direction) in [
            (0, 100., 100., TextDirection::Ltr),
            (1, 200., 300., TextDirection::Rtl),
        ] {
            create(&mut host, mode, request(id, w, h, direction)).unwrap();
            let mut expected = vec![
                ("id", MessageValue::Int(id as i64)),
                ("viewType", MessageValue::String("webview".into())),
                ("direction", MessageValue::Int(id as i64)),
            ];
            if mode == Hybrid {
                expected.push(("hybrid", MessageValue::Bool(true)));
            } else {
                expected.extend([
                    ("width", MessageValue::Float(f64::from(w))),
                    ("height", MessageValue::Float(f64::from(h))),
                ]);
                if mode == TextureOrHybrid {
                    expected.push(("hybridFallback", MessageValue::Bool(true)));
                }
            }
            let map = MessageValue::Map(
                expected
                    .into_iter()
                    .map(|(key, value)| (MessageValue::String(key.into()), value))
                    .collect(),
            );
            assert_eq!(
                host.calls[id as usize],
                (
                    "flutter/platform_views",
                    MethodCall {
                        method: "create".into(),
                        arguments: map
                    }
                ),
            );
        }
        assert_eq!(host.calls.len(), 2);
    }
}

#[test]
fn rejected_factory_does_not_prevent_reusing_the_id_after_registration() {
    use AndroidViewCreationMode::{TextureOrHybrid, TextureOrVirtualDisplay};
    let mut host = Messenger {
        unregistered: Some("web"),
        ..Messenger::default()
    };
    let web = |id, width| AndroidViewCreateRequest {
        view_type: "web",
        ..request(id, width, width, TextDirection::Ltr)
    };
    let err = create(&mut host, TextureOrVirtualDisplay, web(0, 100.)).unwrap_err();
    assert!(matches!(
        err, AndroidViewCreationError::Codec(MethodCodecError::Platform(error))
            if error.code == "unregistered_view_type"
    ));
    host.unregistered = None;
    assert_eq!(
        create(&mut host, TextureOrHybrid, web(0, 1.)).unwrap(),
        AndroidViewCreation::Texture(1000)
    );
    assert_eq!(
        create(&mut host, TextureOrVirtualDisplay, web(1, 1.)).unwrap(),
        AndroidViewCreation::Texture(1001)
    );
    assert_eq!(host.calls.len(), 3);
}

#[test]
fn offset_is_sent_only_after_successful_creation_and_for_actual_moves() {
    use AndroidViewCreationMode::TextureOrVirtualDisplay;
    let mut host = Messenger::default();
    let id = PlatformViewId(7);
    let other = PlatformViewId(8);
    let mut view = FlutterAndroidViewCreation::new(&mut host);
    let offset = Offset::new(10., 20.);
    assert!(!run(view.set_offset(id, offset)).unwrap());
    assert!(!run(view.dispose(id)).unwrap());
    run(view.create(
        TextureOrVirtualDisplay,
        request(id.0, 100., 100., TextDirection::Ltr),
    ))
    .unwrap();
    run(view.create(
        TextureOrVirtualDisplay,
        request(other.0, 100., 100., TextDirection::Ltr),
    ))
    .unwrap();
    assert!(!run(view.set_offset(id, Offset::ZERO)).unwrap());
    assert!(run(view.set_offset(id, offset)).unwrap());
    assert!(!run(view.set_offset(id, offset)).unwrap());
    assert!(run(view.set_offset(other, offset)).unwrap());
    assert!(run(view.dispose(id)).unwrap());
    assert!(!run(view.set_offset(id, Offset::new(9., 8.))).unwrap());
    assert!(!run(view.dispose(id)).unwrap());
    assert!(run(view.set_offset(other, Offset::ZERO)).unwrap());

    assert_eq!(
        host.calls
            .iter()
            .map(|(_, call)| call.method.as_str())
            .collect::<Vec<_>>(),
        ["create", "create", "offset", "offset", "dispose", "offset"]
    );
    for (index, id, left, top) in [(2, 7, 10., 20.), (3, 8, 10., 20.), (5, 8, 0., 0.)] {
        let (channel, call) = &host.calls[index];
        assert_eq!(*channel, "flutter/platform_views");
        assert_eq!(
            &call.arguments,
            &MessageValue::Map(vec![
                (MessageValue::String("id".into()), MessageValue::Int(id)),
                (MessageValue::String("top".into()), MessageValue::Float(top)),
                (
                    MessageValue::String("left".into()),
                    MessageValue::Float(left)
                ),
            ])
        );
    }
    assert_eq!(
        get(&host.calls[4].1.arguments, "hybrid"),
        Some(&MessageValue::Bool(false))
    );
    assert_eq!(host.installed, BTreeSet::from([8]));
}

#[test]
fn hybrid_view_disposal_uses_hybrid_flag_without_sending_an_offset() {
    let mut host = Messenger::default();
    let id = PlatformViewId(7);
    let mut view = FlutterAndroidViewCreation::new(&mut host);
    run(view.create(
        AndroidViewCreationMode::Hybrid,
        request(id.0, 100., 100., TextDirection::Ltr),
    ))
    .unwrap();
    assert!(matches!(
        run(view.set_offset(id, Offset::new(10., 20.))),
        Err(AndroidViewCreationError::HybridOffset)
    ));
    assert!(run(view.dispose(id)).unwrap());
    assert!(!run(view.dispose(id)).unwrap());
    assert_eq!(host.calls.len(), 2);
    assert_eq!(
        get(&host.calls[1].1.arguments, "hybrid"),
        Some(&MessageValue::Bool(true))
    );
    assert!(host.installed.is_empty());
}

#[test]
fn requested_resize_and_acknowledged_texture_size_can_differ() {
    use AndroidViewCreationMode::{Hybrid, TextureOrVirtualDisplay};
    let mut host = Messenger {
        resize_reply: Some(MessageValue::Map(vec![
            (
                MessageValue::String("width".into()),
                MessageValue::Float(499.5),
            ),
            (
                MessageValue::String("height".into()),
                MessageValue::Float(480.25),
            ),
        ])),
        ..Messenger::default()
    };
    let mut view = FlutterAndroidViewCreation::new(&mut host);
    let id = PlatformViewId(1);
    let other = PlatformViewId(0);
    let requested = Size::new(500., 500.);
    assert_eq!(run(view.resize(id, requested)).unwrap(), None);
    run(view.create(
        TextureOrVirtualDisplay,
        request(id.0, 200., 300., TextDirection::Rtl),
    ))
    .unwrap();
    run(view.create(Hybrid, request(other.0, 100., 100., TextDirection::Ltr))).unwrap();
    assert!(matches!(
        run(view.resize(other, requested)),
        Err(AndroidViewCreationError::HybridResize)
    ));
    assert_eq!(
        run(view.resize(id, requested)).unwrap(),
        Some(Size::new(499.5, 480.25))
    );
    assert!(run(view.dispose(id)).unwrap());
    assert_eq!(run(view.resize(id, requested)).unwrap(), None);
    assert_eq!(host.installed, BTreeSet::from([0]));
    let (channel, call) = &host.calls[2];
    assert_eq!(*channel, "flutter/platform_views");
    assert_eq!(call.method, "resize");
    assert_eq!(get(&call.arguments, "id"), Some(&MessageValue::Int(1)));
    assert_eq!(
        get(&call.arguments, "width"),
        Some(&MessageValue::Float(500.))
    );
    assert_eq!(
        get(&call.arguments, "height"),
        Some(&MessageValue::Float(500.))
    );
    assert_eq!(host.calls.len(), 4);
}

#[test]
fn malformed_resize_reply_cannot_publish_an_invalid_logical_size() {
    use AndroidViewCreationMode::TextureOrVirtualDisplay;
    let mut host = Messenger {
        resize_reply: Some(MessageValue::Map(vec![
            (
                MessageValue::String("width".into()),
                MessageValue::Float(f64::INFINITY),
            ),
            (
                MessageValue::String("height".into()),
                MessageValue::Float(32.),
            ),
        ])),
        ..Messenger::default()
    };
    let mut view = FlutterAndroidViewCreation::new(&mut host);
    let id = PlatformViewId(1);
    run(view.create(
        TextureOrVirtualDisplay,
        request(id.0, 20., 20., TextDirection::Ltr),
    ))
    .unwrap();
    assert!(matches!(
        run(view.resize(id, Size::ZERO)),
        Err(AndroidViewCreationError::InvalidSize)
    ));
    assert!(matches!(
        run(view.resize(id, Size::new(500., 500.))),
        Err(AndroidViewCreationError::InvalidResizeReply)
    ));
    assert_eq!(host.calls.len(), 2);
}

#[test]
fn mounted_direction_changes_are_deduplicated_for_texture_and_hybrid_ids() {
    use AndroidViewCreationMode::{Hybrid, TextureOrVirtualDisplay};
    use TextDirection::{Ltr, Rtl};
    for mode in [TextureOrVirtualDisplay, Hybrid] {
        let mut host = Messenger::default();
        let id = PlatformViewId(7);
        let other = PlatformViewId(8);
        let mut view = FlutterAndroidViewCreation::new(&mut host);
        assert!(!run(view.set_direction(id, Rtl)).unwrap());
        run(view.create(mode, request(id.0, 100., 100., Ltr))).unwrap();
        run(view.create(TextureOrVirtualDisplay, request(other.0, 100., 100., Ltr))).unwrap();
        assert!(
            run(view.dispatch_direction(&PlatformViewCommand::SetDirection { id, direction: Rtl }))
                .unwrap()
        );
        assert!(!run(view.set_direction(id, Rtl)).unwrap());
        assert!(!run(view.set_direction(other, Ltr)).unwrap());
        assert!(run(view.set_direction(id, Ltr)).unwrap());
        assert!(run(view.dispose(id)).unwrap());
        assert!(!run(view.set_direction(id, Rtl)).unwrap());

        assert_eq!(
            host.calls
                .iter()
                .map(|(_, call)| call.method.as_str())
                .collect::<Vec<_>>(),
            [
                "create",
                "create",
                "setDirection",
                "setDirection",
                "dispose"
            ]
        );
        for (index, direction) in [(2, 1), (3, 0)] {
            let (channel, call) = &host.calls[index];
            assert_eq!(*channel, "flutter/platform_views");
            assert_eq!(
                &call.arguments,
                &MessageValue::Map(vec![
                    (MessageValue::String("id".into()), MessageValue::Int(7)),
                    (
                        MessageValue::String("direction".into()),
                        MessageValue::Int(direction)
                    ),
                ])
            );
        }
        assert_eq!(host.installed, BTreeSet::from([8]));
    }
}
