//! The mobile engine binds the first window, refuses later ones, and builds
//! the runtime environment from what the native shell reports. None of this
//! needs a GPU: surfaces are only created when the shell reports one.

use incular_config::{EdgeInsets, Locale};
use incular_core::{Color, Size};
use incular_mobile::{
    MobileEngine, MobileEnvironment, install_application, mobile_platform_capabilities,
    take_application,
};
use incular_platform::{CapabilitySupport, PhysicalSize, WindowMetrics, WindowOptions};
use incular_runtime::{Application, RuntimeWake};
use incular_widgets::Widget;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

#[derive(Default)]
struct CountingWake(AtomicUsize);

impl RuntimeWake for CountingWake {
    fn wake(&self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}

fn application() -> Application {
    Application::new(|_| Widget::box_(Size::new(40., 40.), Color::WHITE)).expect("application")
}

fn engine() -> MobileEngine {
    MobileEngine::new(application(), Arc::new(CountingWake::default()))
}

#[test]
fn pressure_without_a_surface_notifies_once_per_warning_and_keeps_the_window() {
    let mut engine = engine();
    let window = engine.window_id().unwrap();
    let warnings = Arc::new(AtomicUsize::new(0));
    let subscription = engine.application_mut().observe_memory_pressure({
        let warnings = warnings.clone();
        move || {
            warnings.fetch_add(1, Ordering::Relaxed);
        }
    });
    engine.memory_warning();
    engine.surface_destroyed();
    engine.memory_warning();
    assert_eq!(warnings.load(Ordering::Relaxed), 2);
    assert_eq!(engine.window_id(), Some(window));
    assert!(!engine.wants_frame());
    drop(subscription);
    engine.memory_warning();
    assert_eq!(warnings.load(Ordering::Relaxed), 2);
}

#[test]
fn a_status_bar_tap_reaches_its_observers_until_they_unsubscribe() {
    let mut engine = engine();
    let taps = Arc::new(AtomicUsize::new(0));
    let subscription = engine.application_mut().observe_status_bar_tap({
        let taps = taps.clone();
        move || {
            taps.fetch_add(1, Ordering::Relaxed);
        }
    });
    engine.status_bar_tap();
    assert_eq!(taps.load(Ordering::Relaxed), 1);
    drop(subscription);
    engine.status_bar_tap();
    assert_eq!(taps.load(Ordering::Relaxed), 1);
}

#[test]
fn first_window_binds_to_the_native_view() {
    let mut engine = engine();
    let id = engine
        .window_id()
        .expect("the first window is bound at start");
    assert!(engine.application_mut().contains_window(id));
    let capabilities = engine
        .application_mut()
        .window_capabilities(id)
        .expect("bound windows have capabilities");
    assert_eq!(capabilities, mobile_platform_capabilities());
    assert_eq!(
        capabilities.window.request_redraw,
        CapabilitySupport::Supported
    );
}

#[test]
fn later_windows_are_refused_and_closed() {
    let mut engine = engine();
    let first = engine.window_id().unwrap();
    let second = engine
        .application_mut()
        .open_window(
            WindowOptions::default(),
            Widget::box_(Size::new(10., 10.), Color::BLACK),
        )
        .expect("the runtime accepts the request")
        .id();
    engine.process_runtime_work();
    assert_eq!(engine.window_id(), Some(first));
    assert!(engine.application_mut().contains_window(first));
    assert!(!engine.application_mut().contains_window(second));
}

#[test]
fn frames_wait_for_a_surface() {
    let mut engine = engine();
    assert!(!engine.wants_frame());
    assert!(!engine.sync_delayed_frame_wake());
    assert_eq!(engine.frame_deadline(), None);
    assert!(!engine.frame(incular_core::time::Instant::now()));
}

#[test]
fn environment_snapshot_merges_insets_and_defaults() {
    let french: Locale = "fr-FR".parse().unwrap();
    let environment = MobileEnvironment {
        view_padding: EdgeInsets {
            left: 0.,
            top: 24.,
            right: 0.,
            bottom: 16.,
        },
        view_insets: EdgeInsets {
            left: 0.,
            top: 0.,
            right: 0.,
            bottom: 300.,
        },
        text_scale: Some(1.3),
        locales: Some(vec![french.clone()]),
        ..MobileEnvironment::default()
    };
    let snapshot = environment.snapshot(WindowMetrics::new(PhysicalSize::new(1080, 2400), 2.5));
    assert_eq!(snapshot.viewport, Size::new(432., 960.));
    assert_eq!(snapshot.physical_width, 1080);
    assert_eq!(snapshot.scale_factor, 2.5);
    assert_eq!(snapshot.safe_insets.top, 24.);
    // The keyboard covers the 16 px bottom padding, so no safe bottom is left.
    assert_eq!(snapshot.safe_insets.bottom, 0.);
    assert_eq!(snapshot.view_padding.bottom, 16.);
    assert!((snapshot.text_scale - 1.3).abs() < 1e-6);
    assert_eq!(snapshot.locales.first(), Some(&french));
    assert!(snapshot.input.touch);
    assert!(snapshot.window_focused);
}

#[test]
fn installed_application_is_taken_once() {
    assert!(take_application().is_none());
    install_application(application());
    assert!(take_application().is_some());
    assert!(take_application().is_none());
}

#[test]
fn mounted_mobile_feedback_is_ordered_window_local_and_drains_once() {
    use incular_config::{Constraints, TargetPlatform};
    use incular_core::time::Instant;
    use incular_mobile::MobileFeedback;
    use incular_platform::{HapticFeedbackType, PlatformEvent, SystemSoundType, WindowEvent};
    use incular_widgets::{Builder, Feedback};
    use std::{cell::RefCell, rc::Rc};

    let feedback = Rc::new(RefCell::new(None));
    let app = Application::new({
        let feedback = feedback.clone();
        move |_| {
            let feedback = feedback.clone();
            let view = Builder::new(move |context| {
                feedback.borrow_mut().replace(Feedback::of(context));
                Widget::box_(Size::new(40., 40.), Color::WHITE)
            });
            Widget::environment_scope(TargetPlatform::Ios, view.into())
        }
    })
    .unwrap();
    let mut mobile = MobileEngine::new(app, Arc::new(CountingWake::default()));
    let mut other = engine();
    let id = mobile.window_id().unwrap();
    let size = PhysicalSize::new(100, 100);
    let app = mobile.application_mut();
    app.handle_window_event(WindowEvent::platform(
        id,
        PlatformEvent::Metrics(WindowMetrics::new(size, 1.)),
    ));
    app.run_window_frame_at(
        id,
        Constraints::tight(Size::new(100., 100.)),
        Instant::now(),
    )
    .unwrap()
    .expect("a CPU frame mounts without a native surface");
    let gesture = feedback.borrow_mut().take().expect("mounted gesture");
    let sound = mobile.application_mut().window_system_sound(id).unwrap();

    assert!(mobile.take_feedback().is_empty());
    gesture.for_tap(); // Silent on iOS.
    gesture.for_long_press();
    sound.play(SystemSoundType::Tick);
    assert_eq!(
        mobile.take_feedback(),
        [
            MobileFeedback::Sound(SystemSoundType::Click),
            MobileFeedback::Haptic(HapticFeedbackType::HeavyImpact),
            MobileFeedback::Sound(SystemSoundType::Tick),
        ]
    );
    assert!(mobile.take_feedback().is_empty());
    assert!(other.take_feedback().is_empty());
}

#[test]
fn android_pen_request_reaches_the_mobile_host_once_after_configuring_the_editor() {
    use incular_config::{Constraints, TextDirection};
    use incular_core::{PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, time::Instant};
    use incular_mobile::TouchSample;
    use incular_platform::{PlatformEvent, TextInputCommand, WindowEvent};
    use incular_widgets::{
        EditableText, TextSelectionGestureDetectorBuilder, internal::TextEditingController,
    };
    use std::{cell::Cell, rc::Rc};

    let app = Application::new(|_| {
        let editor = EditableText::new(TextEditingController::with_text("Lorem ipsum"))
            .text_direction(TextDirection::Ltr);
        TextSelectionGestureDetectorBuilder::new()
            .build_gesture_detector(editor)
            .into()
    })
    .unwrap();
    let mut mobile = MobileEngine::new(app, Arc::new(CountingWake::default()));
    let probes = Rc::new(Cell::new(0));
    mobile.set_android_stylus_handwriting_query({
        let probes = probes.clone();
        move || {
            probes.set(probes.get() + 1);
            true
        }
    });

    let id = mobile.window_id().unwrap();
    let app = mobile.application_mut();
    app.handle_window_event(WindowEvent::platform(
        id,
        PlatformEvent::Metrics(WindowMetrics::new(PhysicalSize::new(400, 120), 1.)),
    ));
    app.run_window_frame_at(
        id,
        Constraints::tight(Size::new(400., 120.)),
        Instant::now(),
    )
    .unwrap()
    .expect("mount editor before the pen event");
    assert!(!mobile.take_android_stylus_handwriting_start());
    assert!(mobile.take_text_input_commands().is_empty());

    let pointer = TouchSample {
        pointer: 1,
        device: 1,
        phase: PointerPhase::Down,
        kind: PointerDeviceKind::Stylus,
        x: 40.,
        y: 10.,
        pressure: None,
        buttons: PRIMARY_POINTER_BUTTON,
        button: Some(PRIMARY_POINTER_BUTTON),
        stylus: None,
        time: Instant::now(),
        embedder_id: 0,
    };
    mobile.touch(pointer);
    let input = mobile.take_text_input_commands();
    assert!(
        input
            .iter()
            .any(|command| matches!(command, TextInputCommand::SetClient { .. }))
    );
    assert!(mobile.take_android_stylus_handwriting_start());
    assert!(!mobile.take_android_stylus_handwriting_start());
    mobile.touch(TouchSample {
        phase: PointerPhase::Up,
        buttons: 0,
        ..pointer
    });
    assert!(!mobile.take_android_stylus_handwriting_start());
    assert_eq!(probes.get(), 1);
}

#[test]
fn frame_rate_requests_have_typed_results_and_no_detached_vote() {
    use incular_platform::{FrameRate, FrameRatePreference as Rate, PlatformOperationErrorKind};
    let exact = Rate::Exactly(FrameRate::new(30).unwrap());
    let cap = Rate::AtMost(FrameRate::new(30).unwrap());
    for supported in [false, true] {
        let mut engine = MobileEngine::new_with_frame_rate_support(
            application(),
            Arc::new(CountingWake::default()),
            supported,
        );
        let id = engine.window_id().unwrap();
        let handle = engine.application_mut().window_handle(id).unwrap();
        assert_eq!(
            handle.capabilities().window.exact_frame_rate.is_supported(),
            supported
        );
        let mut request = handle.set_frame_rate(cap).unwrap();
        engine.process_runtime_work();
        assert_eq!(request.try_result(), Some(Ok(())));
        let mut request = handle.set_frame_rate(exact).unwrap();
        engine.process_runtime_work();
        let result = request.try_result().unwrap();
        if supported {
            assert!(result.is_ok());
        } else {
            assert_eq!(
                result.unwrap_err().kind(),
                PlatformOperationErrorKind::Unsupported
            );
        }
        assert_eq!(engine.native_frame_rate(), Rate::Automatic);
        assert!(!engine.wants_frame());
        assert_eq!(engine.frame_deadline(), None);
        engine.app_lifecycle(incular_platform::AppLifecycleState::Paused);
        assert_eq!(engine.native_frame_rate(), Rate::Automatic);
        engine.surface_destroyed();
        assert_eq!(engine.native_frame_rate(), Rate::Automatic);
    }
}

#[test]
fn exact_startup_preference_is_reported_as_unsupported_on_old_hosts() {
    use incular_platform::{FrameRate, FrameRatePreference as Rate, PlatformOperationErrorKind};
    let mut options = WindowOptions::new("exact cadence");
    options.frame_rate = Rate::Exactly(FrameRate::new(60).unwrap());
    let app =
        Application::new_with_options(options, |_| Widget::box_(Size::new(40., 40.), Color::WHITE))
            .unwrap();
    let mut engine = MobileEngine::new(app, Arc::new(CountingWake::default()));
    let id = engine.window_id().unwrap();
    assert_eq!(
        engine
            .application_mut()
            .window_diagnostics(id)
            .unwrap()
            .last_platform_error
            .unwrap()
            .kind(),
        PlatformOperationErrorKind::Unsupported,
    );
    assert_eq!(engine.native_frame_rate(), Rate::Automatic);
    // Publishing screen protection later does not accidentally remove the
    // native-rate capability from a supported host.
    let mut supported = MobileEngine::new_with_frame_rate_support(
        application(),
        Arc::new(CountingWake::default()),
        true,
    );
    let id = supported.window_id().unwrap();
    supported.set_content_sensitivity(incular_config::ContentSensitivity::Sensitive);
    assert!(
        supported
            .application_mut()
            .window_capabilities(id)
            .unwrap()
            .window
            .exact_frame_rate
            .is_supported()
    );
}

#[cfg(feature = "devtools")]
#[test]
fn mobile_devtools_routes_commands_on_the_engine_wake_and_revokes_on_lease_eof() {
    use incular_devtools_protocol::{
        Hello, Message, PROTOCOL_VERSION, PeerKind, RequestMethod, ResponsePayload,
        mobile::{
            LAUNCH_FILE, LEASE_ACCEPTED, LEASE_VERSION, LaunchRequest, LeaseHello, READY_FILE,
            Ready,
        },
    };
    use std::{
        net::TcpStream,
        thread,
        time::{Duration, Instant},
    };
    use tungstenite::Message as Ws;

    let dir = tempfile::tempdir().unwrap();
    let wake = Arc::new(CountingWake::default());
    let mut engine = MobileEngine::new(application(), wake.clone());
    // A compiled optional feature alone does not start a listener.
    engine.enable_devtools(dir.path(), wake.clone()).unwrap();
    assert!(!dir.path().join(READY_FILE).exists());
    let launch = LaunchRequest {
        host_pid: 4242,
        nonce: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into(),
        auth_token: "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".into(),
    };
    std::fs::write(
        dir.path().join(LAUNCH_FILE),
        serde_json::to_vec(&launch).unwrap(),
    )
    .unwrap();
    engine.enable_devtools(dir.path(), wake.clone()).unwrap();
    let ready: Ready =
        serde_json::from_slice(&std::fs::read(dir.path().join(READY_FILE)).unwrap()).unwrap();
    assert!(ready.matches(&launch));
    let client = thread::spawn(move || {
        let connect = || {
            let stream = TcpStream::connect(("127.0.0.1", ready.port)).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            stream
                .set_write_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            tungstenite::client(format!("ws://127.0.0.1:{}", ready.port), stream)
                .unwrap()
                .0
        };
        let mut lease = connect();
        lease
            .send(Ws::Text(
                serde_json::to_string(&LeaseHello {
                    mobile_lease: LEASE_VERSION,
                    auth_token: launch.auth_token.clone(),
                })
                .unwrap(),
            ))
            .unwrap();
        assert_eq!(lease.read().unwrap(), Ws::Text(LEASE_ACCEPTED.into()));
        let mut client = connect();
        client
            .send(Ws::Text(
                serde_json::to_string(&Hello {
                    protocol_version: PROTOCOL_VERSION,
                    devtools_version: "mobile-engine-test".into(),
                    kind: PeerKind::Devtools,
                    auth_token: launch.auth_token,
                    take_over: false,
                })
                .unwrap(),
            ))
            .unwrap();
        let receive = |client: &mut tungstenite::WebSocket<TcpStream>, id| {
            loop {
                let Ws::Text(text) = client.read().unwrap() else {
                    continue;
                };
                if let Message::Response {
                    request_id,
                    payload: Ok(ResponsePayload::TargetInfo(info)),
                } = serde_json::from_str::<Message>(&text).unwrap()
                    && request_id == id
                {
                    return info;
                }
            }
        };
        assert_eq!(receive(&mut client, 0).pid, 4242);
        client
            .send(Ws::Text(
                serde_json::to_string(&Message::Request {
                    request_id: 1,
                    body: RequestMethod::GetTargetInfo,
                })
                .unwrap(),
            ))
            .unwrap();
        let info = receive(&mut client, 1);
        assert_eq!(info.pid, 4242);
        assert_eq!(info.windows.len(), 1);
        ready.port
    });
    let until = Instant::now() + Duration::from_secs(5);
    while !client.is_finished() && Instant::now() < until {
        engine.process_runtime_work();
        thread::sleep(Duration::from_millis(1));
    }
    assert!(client.is_finished(), "mobile UI command pump timed out");
    let port = client.join().unwrap();
    assert!(wake.0.load(Ordering::Relaxed) > 0);
    // The app still has its original window; the transport, not the app, stops.
    let window = engine.window_id();
    let until = Instant::now() + Duration::from_secs(3);
    loop {
        engine.process_runtime_work();
        if TcpStream::connect(("127.0.0.1", port)).is_err() {
            break;
        }
        assert!(
            Instant::now() < until,
            "mobile CLI lease did not revoke its listener"
        );
        thread::sleep(Duration::from_millis(10));
    }
    engine.process_runtime_work();
    assert_eq!(engine.window_id(), window);
    assert!(!engine.wants_frame());
}
