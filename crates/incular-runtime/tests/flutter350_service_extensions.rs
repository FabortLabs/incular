//! Flutter's named service extensions: string parameters in, JSON out, and a
//! state-changed event for each write.
#![cfg(debug_assertions)]

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    time::Instant,
};

use incular_config::{Brightness, Constraints, TargetPlatform, TextDirection};
use incular_core::{Color, Size};
use incular_platform::{PlatformChannelProfiler, WindowId};
use incular_runtime::{
    Application, SERVICE_EXTENSION_STATE_CHANGED, ServiceEvent, ServiceExtensionError,
};
use incular_widgets::{Center, Directionality, Text, Widget};
use serde_json::{Map, Value, json};

fn parameters(entries: &[(&str, &str)]) -> HashMap<String, String> {
    entries
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect()
}

fn frame(app: &mut Application, window: WindowId) {
    app.run_window_frame_at(
        window,
        Constraints::tight(Size::new(200., 100.)),
        Instant::now(),
    )
    .unwrap();
}

fn call(app: &mut Application, name: &str, entries: &[(&str, &str)]) -> Value {
    Value::Object(
        app.call_service_extension(name, &parameters(entries))
            .result()
            .expect("the extension answers at once")
            .unwrap(),
    )
}

fn idle_app() -> (Application, WindowId) {
    let mut app =
        Application::new(|_| Center::new(Widget::box_(Size::new(40., 20.), Color::WHITE)).into())
            .unwrap();
    let window = app.primary_window();
    for _ in 0..8 {
        frame(&mut app, window);
        if !app.frame_requested(window) {
            return (app, window);
        }
    }
    panic!("the application never became idle");
}

type Events = Rc<RefCell<Vec<ServiceEvent>>>;

fn record(app: &mut Application) -> (Events, incular_runtime::ServiceEventSubscription) {
    let events = Events::default();
    let subscription = app.on_service_event({
        let events = events.clone();
        move |event| events.borrow_mut().push(event.clone())
    });
    (events, subscription)
}

fn changed(name: &str, value: &str) -> Map<String, Value> {
    let Value::Object(data) = json!({ "extension": format!("ext.flutter.{name}"), "value": value })
    else {
        unreachable!()
    };
    data
}

/// Each switch with whether turning it on and off again needs a frame.
#[test]
fn bool_switches_answer_announce_and_only_draw_when_the_picture_changes() {
    let (mut app, window) = idle_app();
    let (events, _subscription) = record(&mut app);
    for (name, initial, on_draws, off_draws) in [
        ("debugPaint", false, true, true),
        ("debugPaintBaselinesEnabled", false, true, true),
        ("debugDisableClipLayers", false, true, true),
        ("debugDisablePhysicalShapeLayers", false, true, true),
        ("debugDisableOpacityLayers", false, true, true),
        ("invertOversizedImages", false, true, true),
        ("repaintRainbow", false, false, true),
        ("profileWidgetBuilds", false, false, false),
        ("profileUserWidgetBuilds", false, false, false),
        ("profileRenderObjectPaints", false, false, false),
        ("profileRenderObjectLayouts", false, false, false),
        ("profilePlatformChannels", false, false, false),
        ("showPerformanceOverlay", false, false, false),
        ("debugAllowBanner", true, false, false),
    ] {
        let enabled = |on: bool| json!({ "enabled": on.to_string() });
        assert_eq!(call(&mut app, name, &[]), enabled(initial), "{name}");
        assert!(events.borrow().is_empty(), "{name} announces only writes");
        for (value, draws) in [
            (!initial, on_draws),
            (!initial, false),
            (initial, off_draws),
        ] {
            let text = value.to_string();
            assert_eq!(
                call(&mut app, name, &[("enabled", &text)]),
                enabled(value),
                "{name}"
            );
            assert_eq!(app.frame_requested(window), draws, "{name} -> {value}");
            let event = events.borrow_mut().pop().expect(name);
            assert_eq!(event.kind, SERVICE_EXTENSION_STATE_CHANGED);
            assert_eq!(event.data, changed(name, &text));
            while app.frame_requested(window) {
                frame(&mut app, window);
            }
        }
        assert_eq!(call(&mut app, name, &[]), enabled(initial), "{name}");
    }
    assert!(!PlatformChannelProfiler::shared().enabled());
}

#[test]
fn a_window_opened_later_starts_with_the_switches_that_are_on() {
    let (mut app, _) = idle_app();
    call(&mut app, "debugPaint", &[("enabled", "true")]);
    let second = app
        .open_window(
            incular_platform::WindowOptions::default(),
            Widget::box_(Size::new(10., 10.), Color::BLACK),
        )
        .unwrap()
        .id();
    frame(&mut app, second);
    assert_eq!(
        call(&mut app, "debugPaint", &[]),
        json!({ "enabled": "true" })
    );
    call(&mut app, "debugPaint", &[("enabled", "false")]);
    assert_eq!(
        call(&mut app, "debugPaint", &[]),
        json!({ "enabled": "false" })
    );
}

#[test]
fn time_dilation_and_strings_round_trip_as_text() {
    let (mut app, window) = idle_app();
    let (events, _subscription) = record(&mut app);
    let dilation = |value: &str| json!({ "timeDilation": value });
    assert_eq!(call(&mut app, "timeDilation", &[]), dilation("1.0"));
    assert_eq!(
        call(&mut app, "timeDilation", &[("timeDilation", "100.0")]),
        dilation("100.0")
    );
    assert_eq!(
        events.borrow_mut().pop().unwrap().data,
        changed("timeDilation", "100.0")
    );
    for invalid in ["0", "fast"] {
        assert!(matches!(
            app.call_service_extension("timeDilation", &parameters(&[("timeDilation", invalid)]))
                .result(),
            Some(Err(ServiceExtensionError::InvalidParameter { .. }))
        ));
    }
    call(&mut app, "timeDilation", &[("timeDilation", "1")]);
    assert_eq!(call(&mut app, "timeDilation", &[]), dilation("1.0"));
    assert!(!app.frame_requested(window));
    events.borrow_mut().clear();

    for name in ["activeDevToolsServerAddress", "connectedVmServiceUri"] {
        assert_eq!(call(&mut app, name, &[]), json!({ "value": "" }));
        let address = "http://127.0.0.1:9101";
        assert_eq!(
            call(&mut app, name, &[("value", address)]),
            json!({ "value": address })
        );
        assert_eq!(
            events.borrow_mut().pop().unwrap().data,
            changed(name, address)
        );
        assert_eq!(call(&mut app, name, &[]), json!({ "value": address }));
        assert!(!app.frame_requested(window));
    }
    assert_eq!(
        call(&mut app, "evict", &[("value", "test")]),
        json!({ "value": "" })
    );
}

fn text(value: &'static str) -> Widget {
    Directionality::new(TextDirection::Ltr, Text::new(value)).into()
}

#[test]
fn rebuilding_extensions_answer_with_the_frame_that_shows_the_result() {
    let builds = Rc::new(Cell::new(0));
    let mut app = Application::new({
        let builds = builds.clone();
        move |_| {
            builds.set(builds.get() + 1);
            text("a")
        }
    })
    .unwrap();
    let window = app.primary_window();
    while app.frame_requested(window) {
        frame(&mut app, window);
    }
    let before = builds.get();
    let reply = app.call_service_extension("ext.flutter.reassemble", &HashMap::new());
    assert!(!reply.is_complete());
    assert!(app.frame_requested(window));
    frame(&mut app, window);
    assert_eq!(reply.result(), Some(Ok(Map::new())));
    assert_eq!(builds.get(), before + 1);

    let host = TargetPlatform::current();
    let (events, _subscription) = record(&mut app);
    for (value, expected) in [("iOS", TargetPlatform::Ios), ("bogus", host)] {
        let reply =
            app.call_service_extension("platformOverride", &parameters(&[("value", value)]));
        assert!(!reply.is_complete());
        assert_eq!(TargetPlatform::current(), expected);
        assert_eq!(
            events.borrow_mut().pop().unwrap().data,
            changed("platformOverride", expected.name())
        );
        frame(&mut app, window);
        assert_eq!(
            Value::Object(reply.result().unwrap().unwrap()),
            json!({ "value": expected.name() })
        );
    }

    assert_eq!(
        call(&mut app, "brightnessOverride", &[]),
        json!({ "value": "Brightness.light" })
    );
    let reply = app.call_service_extension(
        "brightnessOverride",
        &parameters(&[("value", "Brightness.dark")]),
    );
    frame(&mut app, window);
    assert!(reply.is_complete());
    // The host may report its own while a tool overrides it.
    let light = incular_config::RuntimeEnvironment {
        brightness: Brightness::Light,
        ..Default::default()
    };
    app.set_window_environment(window, light);
    assert_eq!(
        call(&mut app, "brightnessOverride", &[]),
        json!({ "value": "Brightness.dark" })
    );
    app.call_service_extension("brightnessOverride", &parameters(&[("value", "")]));
    assert_eq!(
        call(&mut app, "brightnessOverride", &[]),
        json!({ "value": "Brightness.light" })
    );
}

#[test]
fn dumps_and_first_frame_flags_describe_the_mounted_application() {
    let mut app = Application::new(|_| text("a")).unwrap();
    let window = app.primary_window();
    app.set_semantics_enabled(window, false);
    let sent = |on: &str| json!({ "enabled": on });
    assert_eq!(call(&mut app, "didSendFirstFrameEvent", &[]), sent("false"));
    frame(&mut app, window);
    app.note_presented(window, true);
    assert_eq!(call(&mut app, "didSendFirstFrameEvent", &[]), sent("true"));
    assert_eq!(
        call(&mut app, "didSendFirstFrameRasterizedEvent", &[]),
        sent("true")
    );

    let dump = |app: &mut Application, name: &str| {
        call(app, name, &[])["data"].as_str().unwrap().to_owned()
    };
    let tree = dump(&mut app, "debugDumpApp");
    assert!(tree.contains(" - DEBUG MODE\n"), "{tree}");
    assert!(tree.contains("Text"), "{tree}");
    let render = dump(&mut app, "debugDumpRenderTree");
    assert!(render.starts_with("RenderView#"), "{render}");
    // A view with a child draws a line beside its properties.
    let properties = render.replace("\n │", "\n  ");
    for line in [
        "\n   debug mode enabled - ",
        " (in physical pixels)\n   device pixel ratio: 1.0 (physical pixels per logical pixel)\n",
        " at 1.0x (in\n     logical pixels)\n",
    ] {
        assert!(properties.contains(line), "{line:?} in {render}");
    }
    let layers = dump(&mut app, "debugDumpLayerTree");
    assert!(layers.starts_with("TransformLayer#"), "{layers}");
    let focus = dump(&mut app, "debugDumpFocusTree");
    assert!(focus.starts_with("FocusManager#"), "{focus}");
    assert!(focus.contains(" └─rootScope: FocusScopeNode#"), "{focus}");
    for name in [
        "debugDumpSemanticsTreeInTraversalOrder",
        "debugDumpSemanticsTreeInInverseHitTestOrder",
    ] {
        let semantics = dump(&mut app, name);
        assert!(
            semantics.starts_with("Semantics not generated for RenderView#"),
            "{semantics}"
        );
        assert!(
            semantics.ends_with(
                "To generate semantics, try turning on an assistive technology (like VoiceOver or TalkBack) on your device."
            ),
            "{semantics}"
        );
    }

    assert!(app.close_window(window));
    assert!(
        dump(&mut app, "debugDumpApp").ends_with(" - DEBUG MODE\n<no tree currently mounted>\n")
    );
}

#[test]
fn applications_register_their_own_and_exit_ends_the_application() {
    let (mut app, _) = idle_app();
    let level = Rc::new(RefCell::new("low".to_owned()));
    app.register_string_service_extension(
        "example.level",
        {
            let level = level.clone();
            move |_| level.borrow().clone()
        },
        {
            let level = level.clone();
            move |_, value| value.clone_into(&mut level.borrow_mut())
        },
    )
    .unwrap();
    assert_eq!(
        app.register_service_extension("debugPaint", |_, _| Ok(Map::new())),
        Err(ServiceExtensionError::AlreadyRegistered(
            "debugPaint".into()
        ))
    );
    let (events, _subscription) = record(&mut app);
    assert_eq!(
        call(&mut app, "ext.flutter.example.level", &[("value", "high")]),
        json!({ "value": "high" })
    );
    assert_eq!(events.borrow()[0].data, changed("example.level", "high"));
    let names = app.service_extension_names();
    assert!(names.iter().any(|name| name == "example.level"));
    for name in &names {
        assert!(app.has_service_extension(name), "{name}");
    }
    assert_eq!(
        app.call_service_extension("missing", &HashMap::new())
            .result(),
        Some(Err(ServiceExtensionError::NotRegistered("missing".into())))
    );
    assert_eq!(call(&mut app, "exit", &[]), json!({}));
    assert!(app.should_exit());
}
