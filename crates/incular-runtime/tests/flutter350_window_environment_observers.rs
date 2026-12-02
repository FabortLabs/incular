//! Typed platform environment delivery through real retained window events.
use std::{cell::RefCell, rc::Rc};

use incular_config::{Brightness, Constraints, Locale, RuntimeEnvironment};
use incular_core::{Color, FlutterError, Size, time::Instant};
use incular_platform::{PhysicalSize, PlatformEvent, WindowEvent, WindowMetrics};
use incular_runtime::{Application, WindowEnvironmentChangeKind as Change};
use incular_widgets::Widget;

type BuildLog = Rc<RefCell<RuntimeEnvironment>>;

fn fixture() -> (Application, BuildLog) {
    let latest = BuildLog::default();
    let app = Application::new({
        let latest = latest.clone();
        move |context| {
            latest.replace(context.environment());
            Widget::box_(Size::new(1., 1.), Color::WHITE)
        }
    })
    .unwrap();
    (app, latest)
}

fn verify(
    kind: Change,
    event: impl FnOnce(RuntimeEnvironment) -> PlatformEvent,
    check: impl Fn(&RuntimeEnvironment),
) {
    let (mut app, build) = fixture();
    let window = app.primary_window();
    let mut input_snapshot = build.borrow().clone();
    // The window's live metrics are used instead of assuming a default view.
    let initial = app.window_diagnostics(window).unwrap();
    input_snapshot.physical_width = initial.physical_size.width;
    input_snapshot.physical_height = initial.physical_size.height;
    input_snapshot.scale_factor = initial.scale_factor;

    let trace = Rc::new(RefCell::new(Vec::new()));
    let observed = Rc::new(RefCell::new(Vec::new()));
    let _throws = app.observe_window_environment({
        let trace = trace.clone();
        move |_| {
            trace.borrow_mut().push("first".to_owned());
            panic!("window observer failed");
        }
    });
    let _following = app.observe_window_environment({
        let trace = trace.clone();
        let observed = observed.clone();
        move |notification| {
            trace.borrow_mut().push("following".to_owned());
            observed.borrow_mut().push((
                notification.window,
                notification.kind,
                notification.environment.clone(),
            ));
        }
    });
    FlutterError::with_error_handler(
        {
            let trace = trace.clone();
            move |details| {
                trace
                    .borrow_mut()
                    .push(details.summary().as_str().to_owned())
            }
        },
        || app.handle_window_event(WindowEvent::platform(window, event(input_snapshot))),
    );
    assert_eq!(
        trace.take(),
        ["first", "window observer failed", "following"]
    );
    let events = observed.take();
    assert_eq!(events.len(), 1);
    assert_eq!((events[0].0, events[0].1), (window, kind));
    check(&events[0].2);

    let view_size = events[0].2.viewport;
    app.run_window_frame_at(window, Constraints::tight(view_size), Instant::now())
        .unwrap()
        .unwrap();
    check(&build.borrow());
}

#[test]
fn resized_native_metrics_are_applied_before_following_observers() {
    verify(
        Change::Metrics,
        |_| PlatformEvent::Metrics(WindowMetrics::new(PhysicalSize::new(800, 600), 2.)),
        |state| {
            assert_eq!((state.physical_width, state.physical_height), (800, 600));
            assert_eq!(state.scale_factor, 2.);
            assert_eq!(state.viewport, Size::new(400., 300.));
        },
    );
}

#[test]
fn platform_text_scale_is_visible_after_a_failed_observer() {
    verify(
        Change::TextScale,
        |mut state| {
            state.text_scale = 1.375;
            PlatformEvent::Environment(state)
        },
        |state| assert_eq!(state.text_scale, 1.375),
    );
}

#[test]
fn platform_brightness_is_visible_after_a_failed_observer() {
    verify(
        Change::Brightness,
        |mut state| {
            state.brightness = Brightness::Dark;
            PlatformEvent::Environment(state)
        },
        |state| assert_eq!(state.brightness, Brightness::Dark),
    );
}

#[test]
fn accessibility_flags_arrive_as_one_committed_update() {
    verify(
        Change::AccessibilityFeatures,
        |mut state| {
            state.reduced_motion = true;
            state.high_contrast = true;
            state.accessible_navigation = true;
            PlatformEvent::Environment(state)
        },
        |state| assert!(state.reduced_motion && state.high_contrast && state.accessible_navigation),
    );
}

#[test]
fn ordered_locales_arrive_intact_after_a_failed_observer() {
    verify(
        Change::Locales,
        |mut state| {
            state.locales = ["ta-IN", "en-IN"]
                .map(|locale| locale.parse::<Locale>().unwrap())
                .into();
            PlatformEvent::Environment(state)
        },
        |state| {
            let actual = state
                .locales
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>();
            assert_eq!(actual, ["ta-IN", "en-IN"]);
        },
    );
}

#[test]
fn batched_updates_have_stable_kind_order_and_unsubscribing_stops_delivery() {
    let (mut app, build) = fixture();
    let window = app.primary_window();
    let observed = Rc::new(RefCell::new(Vec::new()));
    let subscription = app.observe_window_environment({
        let observed = observed.clone();
        move |event| observed.borrow_mut().push(event.kind)
    });
    let mut state = build.borrow().clone();
    state.view_insets.bottom = 123.;
    state.text_scale = 2.;
    state.brightness = Brightness::Dark;
    state.reduced_motion = true;
    state.locales = vec!["ta-IN".parse().unwrap()];
    assert!(app.set_window_environment(window, state.clone()));
    assert_eq!(
        observed.take(),
        [
            Change::Metrics,
            Change::TextScale,
            Change::Brightness,
            Change::AccessibilityFeatures,
            Change::Locales
        ],
    );
    assert!(!app.set_window_environment(window, state.clone()));
    assert!(observed.borrow().is_empty());
    drop(subscription);
    state.text_scale = 1.;
    assert!(app.set_window_environment(window, state));
    assert!(observed.borrow().is_empty());
}

#[test]
fn every_environment_category_allows_registration_inside_its_notification() {
    for kind in [
        Change::Metrics,
        Change::TextScale,
        Change::Brightness,
        Change::AccessibilityFeatures,
        Change::Locales,
    ] {
        let (mut app, build) = fixture();
        let window = app.primary_window();
        let mut baseline = build.borrow().clone();
        let diagnostics = app.window_diagnostics(window).unwrap();
        baseline.physical_width = diagnostics.physical_size.width;
        baseline.physical_height = diagnostics.physical_size.height;
        baseline.scale_factor = diagnostics.scale_factor;
        let registrar = app.window_environment_observers();
        let late = Rc::new(RefCell::new(None));
        let log = Rc::new(RefCell::new(Vec::new()));
        let early = registrar.observe({
            let registrar = registrar.clone();
            let late = late.clone();
            let log = log.clone();
            move |event| {
                if event.kind != kind {
                    return;
                }
                assert_eq!(event.window, window);
                log.borrow_mut().push("early");
                if late.borrow().is_none() {
                    let log = log.clone();
                    late.replace(Some(registrar.observe(move |event| {
                        if event.kind == kind {
                            assert_eq!(event.window, window);
                            log.borrow_mut().push("late");
                        }
                    })));
                }
            }
        });

        let send = |app: &mut Application, index: usize| {
            let event = if kind == Change::Metrics {
                let size = [
                    PhysicalSize::new(321, 123),
                    PhysicalSize::new(432, 234),
                    PhysicalSize::new(543, 345),
                ][index];
                PlatformEvent::Metrics(WindowMetrics::new(size, 1.))
            } else {
                let mut next = baseline.clone();
                match kind {
                    Change::Metrics => unreachable!(),
                    Change::TextScale => next.text_scale = [1.25, 1.5, 1.75][index],
                    Change::Brightness => {
                        let opposite = match baseline.brightness {
                            Brightness::Light => Brightness::Dark,
                            Brightness::Dark => Brightness::Light,
                        };
                        next.brightness = [opposite, baseline.brightness, opposite][index];
                    }
                    Change::AccessibilityFeatures => {
                        next.high_contrast = if index == 1 {
                            baseline.high_contrast
                        } else {
                            !baseline.high_contrast
                        };
                    }
                    Change::Locales => {
                        next.locales = vec![
                            ["fr-CA", "es-MX", "ja-JP"][index]
                                .parse::<Locale>()
                                .unwrap(),
                        ]
                    }
                }
                PlatformEvent::Environment(next)
            };
            app.handle_window_event(WindowEvent::platform(window, event));
        };

        send(&mut app, 0);
        assert_eq!(log.take(), ["early"], "{kind:?}");
        send(&mut app, 1);
        assert_eq!(log.take(), ["early", "late"], "{kind:?}");
        drop(early);
        drop(late.take());
        send(&mut app, 2);
        assert!(log.borrow().is_empty(), "{kind:?}");
    }
}
