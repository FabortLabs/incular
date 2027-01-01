use super::*;
use crate::devtools_runner::{DevToolsState, RendererMemory};
use incular_config::{Constraints, ContentSensitivity};
use incular_core::Size;
use incular_devtools::{discovery::list_sessions, session::SessionConfig};
use incular_devtools_protocol::{
    DEVTOOLS_VERSION, Hello, Message, PROTOCOL_VERSION, PeerKind, RequestMethod,
};
use incular_runtime::Signal;
use incular_widgets::{
    Column, Directionality, EditableText, SensitiveContent, Text, TextDirection, Widget,
    internal::{ActionSurface, TextEditingController},
};
use std::{
    cell::Cell,
    net::TcpStream,
    rc::Rc,
    sync::mpsc,
    time::{Duration, Instant},
};
use tungstenite::{Message as Frame, WebSocket};

fn connect(record: &incular_devtools_protocol::DiscoveryRecord) -> WebSocket<TcpStream> {
    let timeout = Duration::from_secs(10);
    let tcp = TcpStream::connect_timeout(&([127, 0, 0, 1], record.port).into(), timeout).unwrap();
    tcp.set_read_timeout(Some(timeout)).unwrap();
    tcp.set_write_timeout(Some(timeout)).unwrap();
    let (mut socket, _) =
        tungstenite::client(format!("ws://127.0.0.1:{}/", record.port), tcp).unwrap();
    socket
        .send(Frame::Text(
            serde_json::to_string(&Hello {
                protocol_version: PROTOCOL_VERSION,
                devtools_version: DEVTOOLS_VERSION.into(),
                kind: PeerKind::Devtools,
                auth_token: record.auth_token.clone(),
                take_over: false,
            })
            .unwrap(),
        ))
        .unwrap();
    socket
}
fn read(socket: &mut WebSocket<TcpStream>) -> Message {
    loop {
        match socket.read().unwrap() {
            Frame::Text(text) => return serde_json::from_str(&text).unwrap(),
            Frame::Ping(_) => socket.flush().unwrap(),
            _ => {}
        }
    }
}
fn request(
    socket: &mut WebSocket<TcpStream>,
    id: u64,
    action: AutomationAction,
) -> AutomationResponse {
    let body = RequestMethod::CallServiceExtension {
        name: AUTOMATION_SERVICE.into(),
        parameters: [(
            "request".into(),
            serde_json::to_string(&AutomationRequest {
                window: None,
                action,
            })
            .unwrap(),
        )]
        .into_iter()
        .collect(),
    };
    socket
        .send(Frame::Text(
            serde_json::to_string(&Message::Request {
                request_id: id,
                body,
            })
            .unwrap(),
        ))
        .unwrap();
    loop {
        if let Message::Response {
            request_id,
            payload,
        } = read(socket)
        {
            assert_eq!(request_id, id);
            let ResponsePayload::ServiceExtension { json } = payload.unwrap() else {
                panic!("expected automation service response")
            };
            return serde_json::from_str(&json).unwrap();
        }
    }
}

// Actual loopback authenticated target command pump -> retained Application
// -> normal Simulation input -> frame completion -> actual WGPU offscreen
// readback/PNG. A native window server is intentionally not needed.
#[test]
fn live_automation_roundtrip_and_privacy() {
    let hits = Rc::new(Cell::new(0));
    let controller = TextEditingController::new();
    let private = Signal::new(false);
    let mut options = incular_platform::WindowOptions::new("automation test");
    let viewport = Size::new(320., 240.);
    options.initial_logical_size = viewport;
    let mut app = Application::new_with_options(options, {
        let (hits, controller, private) = (hits.clone(), controller.clone(), private.clone());
        move |_| {
            let tree = Directionality::new(
                TextDirection::Ltr,
                Column::new([
                    Widget::from(
                        ActionSurface::new("Increment")
                            .size(Size::new(120., 40.))
                            .on_press({
                                let hits = hits.clone();
                                move || hits.set(hits.get() + 1)
                            }),
                    ),
                    Widget::from(
                        EditableText::new(controller.clone())
                            .text_direction(TextDirection::Ltr)
                            .placeholder("Search")
                            .size(Size::new(140., 40.)),
                    ),
                    Widget::from(
                        ActionSurface::new("Fail then recover")
                            .size(Size::new(120., 40.))
                            .on_press(|| {
                                let failure =
                                    std::panic::catch_unwind(|| panic!("do-not-expose fresh"));
                                assert!(failure.is_err());
                                incular_core::FlutterError::report_error(
                                    &incular_core::FlutterErrorDetails::new("do-not-expose fresh"),
                                );
                            }),
                    ),
                    Widget::from(
                        ActionSurface::new("Protect")
                            .size(Size::new(120., 40.))
                            .on_press({
                                let private = private.clone();
                                move || {
                                    let _ = private.set(true);
                                }
                            }),
                    ),
                    Widget::from(Text::new("Untrusted app label")),
                    Widget::from(
                        incular_widgets::Semantics::new(Text::new("Hidden subtree label"))
                            .container(true)
                            .explicit_child_nodes(true)
                            .hidden(true),
                    ),
                ]),
            );
            if private.get() {
                SensitiveContent::with_sensitivity(ContentSensitivity::Sensitive, tree).into()
            } else {
                tree.into()
            }
        }
    })
    .unwrap();
    let window = app.primary_window();
    app.run_window_frame_at(window, Constraints::tight(viewport), Instant::now())
        .unwrap();
    let mut gpu =
        pollster::block_on(incular_wgpu::WgpuRenderer::new_headless()).expect("headless WGPU");
    let size = incular_platform::PhysicalSize::new(320, 240);
    gpu.resize(size);
    let mut compositor = incular_host::Compositor::new(|| {}).unwrap();
    let mut surface = incular_host::HostSurface::threaded(
        window,
        gpu,
        incular_platform::WindowMetrics::new(size, 1.),
        &compositor,
    );
    let name = format!(
        "mcp-{}",
        incular_devtools::session::generate_token().unwrap()
    );
    let agent = incular_devtools::spawn(
        SessionConfig {
            app_name: name.clone(),
        },
        app.tokio_handle(),
        Arc::new(|| {}),
    )
    .unwrap();
    let (record, _) = list_sessions()
        .into_iter()
        .find(|(record, _)| record.app_name == name)
        .unwrap();
    let mut state = DevToolsState::new(Some(agent));
    // Exercise #349's real direct-dispatch path both without and with an
    // application hook. The automatic fallback trace must not duplicate it.
    let timing = app.frame_timing_callbacks();
    let subscription = timing.add(|_| panic!("do-not-expose"));
    timing.report(&[]);
    let app_errors = Rc::new(Cell::new(0));
    app = app.on_error({
        let count = app_errors.clone();
        move |_| count.set(count.get() + 1)
    });
    timing.report(&[]);
    drop(subscription);
    assert_eq!(app_errors.get(), 1);
    assert!(
        matches!(
            app.simulation().click("Increment"),
            Err(SimulationError::AppPanicked(_))
        ),
        "local tests still fail fast on recovered panics"
    );
    assert!(
        matches!(
            app.simulation()
                .with_automation_timeout(Duration::ZERO)
                .click("Increment"),
            Err(SimulationError::Timeout)
        ),
        "an old panic must not classify a later timeout"
    );
    let (done, finished) = mpsc::channel();
    std::thread::scope(|scope| {
        let client = scope.spawn(move || {
            let mut socket = connect(&record);
            assert!(matches!(
                read(&mut socket),
                Message::Response {
                    request_id: 0,
                    payload: Ok(ResponsePayload::TargetInfo(_))
                }
            ));
            let mut second = connect(&record);
            assert!(matches!(
                read(&mut second),
                Message::Rejection {
                    code: ErrorCode::SessionBusy,
                    ..
                }
            ));
            let AutomationResponse::Screen { screen } =
                request(&mut socket, 1, AutomationAction::Screen)
            else {
                panic!("expected screen")
            };
            assert!(
                !serde_json::to_string(&screen)
                    .unwrap()
                    .contains("Hidden subtree label"),
                "hidden ancestors cannot expose child labels"
            );
            let row = screen
                .rows
                .iter()
                .find(|row| row.label.as_deref() == Some("Increment"))
                .expect("semantic button");
            assert!(row.bounds[2] > 0. && row.bounds[3] > 0.);
            // This unit fixture lives under src/../tests, which the
            // inspector intentionally classifies as a framework callsite.
            // The external fixture verifies application source locations.
            assert!(row.source.as_ref().is_none_or(|source| source.line > 0));
            assert_eq!(
                request(
                    &mut socket,
                    2,
                    AutomationAction::Tap {
                        target: TapTarget::Label {
                            label: "Increment".into()
                        }
                    }
                ),
                AutomationResponse::Done
            );
            assert_eq!(
                request(
                    &mut socket,
                    21,
                    AutomationAction::Tap {
                        target: TapTarget::Label {
                            label: "Fail then recover".into()
                        }
                    }
                ),
                failure(AutomationFailure::AppPanicked)
            );
            assert_eq!(
                request(
                    &mut socket,
                    22,
                    AutomationAction::Tap {
                        target: TapTarget::Label {
                            label: "Increment".into()
                        }
                    }
                ),
                AutomationResponse::Done
            );
            assert_eq!(
                request(
                    &mut socket,
                    3,
                    AutomationAction::TypeText {
                        text: "hello 🌍".into(),
                        label: Some("Search".into())
                    }
                ),
                AutomationResponse::Done
            );
            assert_eq!(
                request(
                    &mut socket,
                    4,
                    AutomationAction::Scroll {
                        dx: 0.,
                        dy: 30.,
                        position: Some([10., 100.])
                    }
                ),
                AutomationResponse::Done
            );
            let AutomationResponse::Screen { screen } =
                request(&mut socket, 40, AutomationAction::Screen)
            else {
                panic!("expected updated screen");
            };
            assert!(
                !serde_json::to_string(&screen).unwrap().contains("hello 🌍"),
                "editing value must not be returned in semantic screen data"
            );
            let AutomationResponse::Screenshot {
                width,
                height,
                source_width,
                source_height,
                png_base64,
            } = request(
                &mut socket,
                5,
                AutomationAction::Screenshot { max_side: 160 },
            )
            else {
                panic!("expected screenshot")
            };
            assert_eq!(
                (width, height, source_width, source_height),
                (160, 120, 320, 240)
            );
            let png = STANDARD.decode(png_base64).unwrap();
            assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
            assert!(png.len() <= MAX_PNG_BYTES);
            let AutomationResponse::Errors { errors } =
                request(&mut socket, 6, AutomationAction::Errors)
            else {
                panic!("expected error history")
            };
            assert!(
                errors
                    .entries
                    .iter()
                    .any(|entry| entry.summary.contains("raw message withheld"))
            );
            assert!(errors.entries.iter().any(|entry| {
                entry
                    .summary
                    .contains("Framework error at devtools_automation.rs:")
            }));
            assert_eq!(
                errors
                    .entries
                    .iter()
                    .filter(|entry| entry
                        .summary
                        .contains("Framework error at timing_callbacks.rs:"))
                    .count(),
                2,
                "one observed error per real timing callback failure, regardless of app handler"
            );
            assert!(!format!("{errors:?}").contains("do-not-expose"));
            let AutomationResponse::Errors { errors } =
                request(&mut socket, 7, AutomationAction::Errors)
            else {
                panic!("expected error history")
            };
            assert!(errors.entries.is_empty());
            assert_eq!(
                request(
                    &mut socket,
                    8,
                    AutomationAction::Tap {
                        target: TapTarget::Label {
                            label: "Protect".into()
                        }
                    }
                ),
                AutomationResponse::Done
            );
            assert_eq!(
                request(&mut socket, 9, AutomationAction::Screen),
                failure(AutomationFailure::WindowUnavailable)
            );
            assert_eq!(
                request(
                    &mut socket,
                    10,
                    AutomationAction::Screenshot { max_side: 160 }
                ),
                failure(AutomationFailure::CaptureUnavailable)
            );
            done.send(()).unwrap();
        });
        incular_runtime::log(incular_runtime::LogLevel::Error, "test", "do-not-expose");
        incular_core::FlutterError::with_error_handler(
            |_| {},
            || {
                incular_core::FlutterError::report_error(&incular_core::FlutterErrorDetails::new(
                    "do-not-expose",
                ));
            },
        );
        let deadline = Instant::now() + Duration::from_secs(25);
        while matches!(finished.try_recv(), Err(mpsc::TryRecvError::Empty)) {
            assert!(Instant::now() < deadline, "automation timed out");
            let _ = state.drain(&mut app, &RendererMemory::default);
            app.process_simulation_requests();
            while let Some(completion) = compositor.take_completion() {
                let _ = surface.settle(&mut app, completion);
            }
            if surface.ready_for_frame()
                && (app.simulation_frame_pending(window) || app.simulation_capture_pending(window))
            {
                if app.simulation_capture_pending(window) {
                    surface.request_capture();
                }
                if let Some((list, _)) = app
                    .run_window_frame_at(window, Constraints::tight(viewport), Instant::now())
                    .unwrap()
                {
                    let _ = surface.present(&mut app, list);
                }
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        client.join().unwrap();
    });
    assert_eq!(hits.get(), 2);
    assert_eq!(controller.text(), "hello 🌍");
    assert!(private.get());
}

#[test]
fn oversized_and_sensitive_commands_never_return_pixels() {
    let mut app = Application::new(|_| {
        SensitiveContent::with_sensitivity(
            ContentSensitivity::Sensitive,
            Text::new("private").text_direction(TextDirection::Ltr),
        )
        .into()
    })
    .unwrap();
    let window = app.primary_window();
    app.run_window_frame_at(
        window,
        Constraints::tight(Size::new(200., 100.)),
        Instant::now(),
    )
    .unwrap();
    let sim = app.simulation();
    let worker = std::thread::spawn(move || sim.capture_for_automation());
    let deadline = Instant::now() + Duration::from_secs(2);
    while !worker.is_finished() {
        assert!(Instant::now() < deadline);
        app.process_simulation_requests();
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(matches!(
        worker.join().unwrap(),
        Err(SimulationError::CaptureUnavailable(_))
    ));
    assert!(!app.simulation_capture_pending(window));
}

#[test]
fn old_snapshot_never_settles_new_capture_and_policy_is_checked_twice() {
    let private = Signal::new(false);
    let mut app = Application::new({
        let private = private.clone();
        move |_| {
            let child = Text::new("some pixels").text_direction(TextDirection::Ltr);
            if private.get() {
                SensitiveContent::with_sensitivity(ContentSensitivity::Sensitive, child).into()
            } else {
                child.into()
            }
        }
    })
    .unwrap();
    let window = app.primary_window();
    let constraints = Constraints::tight(Size::new(200., 100.));
    app.run_window_frame_at(window, constraints, Instant::now())
        .unwrap();
    let request = app
        .simulation()
        .with_automation_timeout(Duration::from_secs(2));
    let worker = std::thread::spawn(move || request.capture_for_automation());
    while !app.automation_capture_pending(window) {
        assert!(!worker.is_finished());
        app.process_simulation_requests();
        std::thread::park_timeout(Duration::from_millis(1));
    }
    let ticket = app.prepare_automation_capture(window).unwrap();
    let old = Screenshot::from_rgba8(1, 1, vec![1, 2, 3, 4]).unwrap();
    app.complete_simulation_capture_frame(window, true, Some(Ok(old.clone())), None);
    assert!(app.automation_capture_pending(window));
    app.complete_simulation_capture_frame(window, true, Some(Ok(old.clone())), Some(ticket + 1));
    assert!(app.automation_capture_pending(window));
    // The authorized submission was non-sensitive; before its completion
    // arrives the window becomes sensitive. It must still be denied.
    let _ = private.set(true);
    app.run_window_frame_at(window, constraints, Instant::now())
        .unwrap();
    app.complete_simulation_capture_frame(window, true, Some(Ok(old)), Some(ticket));
    assert!(matches!(
        worker.join().unwrap(),
        Err(SimulationError::CaptureUnavailable(_))
    ));
    assert!(!app.automation_capture_pending(window));

    let request = app
        .simulation()
        .with_automation_timeout(Duration::from_millis(5));
    let worker = std::thread::spawn(move || request.click_logical(Offset::new(1., 1.)));
    std::thread::sleep(Duration::from_millis(15));
    let _ = worker.join().unwrap();
    let before = app.window_diagnostics(window).unwrap().input_events;
    app.process_simulation_requests();
    assert_eq!(
        app.window_diagnostics(window).unwrap().input_events,
        before,
        "late queued input must not execute"
    );
}
