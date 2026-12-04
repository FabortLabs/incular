//! Mounted widget ticker scheduling compared to the pinned Flutter tests.

use std::{
    cell::{Cell, OnceCell, RefCell},
    rc::Rc,
    time::Duration,
};

use incular_animation::{AnimationController, scheduler::transient_callback_count};
use incular_config::{Constraints, TextDirection};
use incular_core::{Size, time::Instant};
use incular_navigation::{Navigator, Page, RouteAnimation, RouteTransition};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{Builder, Column, Directionality, SizedBox, Text, TickerMode, Widget};

const SIZE: Size = Size {
    width: 160.,
    height: 120.,
};

fn ticking(controller: &AnimationController) -> Widget {
    Widget::animation_ticker(controller.clone(), SizedBox::expand())
}

#[test]
fn ticker_mode_changes_the_actual_pending_widget_ticker_count_from_zero_to_one_to_zero() {
    let duration = Duration::from_secs(1);
    let controller = AnimationController::new(duration).with_vsync();
    let scene = |enabled| TickerMode::new(enabled, ticking(&controller));
    assert!(format!("{:?}", scene(false)).contains("TickerMode"));
    let time = Instant::now();
    let bounds = Constraints::tight(SIZE);
    let mut runtime = Runtime::new(scene(false).into()).unwrap();
    runtime.run_frame_at(bounds, time).unwrap();
    let _run = controller.repeat(time, false);
    runtime
        .run_frame_at(bounds, time + Duration::from_millis(16))
        .unwrap();
    assert_eq!(transient_callback_count(), 0);
    assert_eq!(controller.value(), 0.);

    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, scene(true).into()).unwrap();
    runtime
        .run_frame_at(bounds, time + Duration::from_millis(32))
        .unwrap();
    assert_eq!(transient_callback_count(), 1);

    runtime.schedule_update(root, scene(false).into()).unwrap();
    runtime
        .run_frame_at(bounds, time + Duration::from_millis(48))
        .unwrap();
    assert_eq!(transient_callback_count(), 0);
    let last_enabled_value = controller.value();
    runtime
        .run_frame_at(bounds, time + Duration::from_millis(64))
        .unwrap();
    assert_eq!(controller.value(), last_enabled_value);
    assert!(!runtime.frame_requested());
    controller.dispose();
}

#[test]
fn route_navigation_mutes_a_covered_ticker_and_restarts_it_after_pop() {
    use incular_navigation::{PageRouteBuilder, RouteRegistry};

    let bounds = Constraints::tight(SIZE);
    let time = Instant::now();
    let controller = AnimationController::new(Duration::from_secs(1)).with_vsync();
    let nav = Navigator::new();
    nav.push_page(Page::new("/", ticking(&controller).with_key("ticker-home")));
    let routes = RouteRegistry::new();
    routes.set_on_generate_route(|settings| {
        (settings.name_option() == Some("/test")).then(|| {
            let duration = Duration::from_millis(300);
            PageRouteBuilder::new(
                "/test",
                Widget::from(Text::new("hello")).with_key("named-leaf"),
            )
            .settings(settings.clone())
            .transition_duration(duration)
            .reverse_transition_duration(duration)
            .transitions_builder(|_, _, child| child)
            .build()
        })
    });
    let bounded = |child: Option<Widget>| {
        SizedBox::from_dimensions(Some(SIZE.width), Some(SIZE.height), child)
    };
    let mut runtime = Runtime::new(bounded(None).into()).unwrap();
    let outlet = Rc::new(RefCell::new(RouteOutlet::new(
        &nav,
        &runtime.spawner().scope(),
    )));
    runtime
        .register_builder(runtime.tree().root().unwrap(), {
            let outlet = outlet.clone();
            move || {
                bounded(Some(
                    Directionality::new(TextDirection::Ltr, outlet.borrow().widget()).into(),
                ))
                .into()
            }
        })
        .unwrap();
    runtime.run_frame_at(bounds, time).unwrap();
    RouteOutlet::attach(&outlet, &mut runtime).unwrap();
    let pump = |runtime: &mut Runtime, millis| {
        RouteOutlet::present_frame_at(
            &outlet,
            runtime,
            bounds,
            time + Duration::from_millis(millis),
        )
        .unwrap();
        transient_callback_count()
    };
    assert_eq!(pump(&mut runtime, 1), 0);
    let _run = controller.repeat(time + Duration::from_millis(1), false);
    assert_eq!(pump(&mut runtime, 17), 1);
    let home = runtime
        .tree()
        .element_with_key(&"ticker-home".into())
        .unwrap();

    routes.navigate(&nav, "/test").unwrap();
    assert!(outlet.borrow().needs_frame());
    assert!(runtime.frame_requested());
    assert!(
        runtime
            .tree()
            .element_with_key(&"named-leaf".into())
            .is_none()
    );
    let push_after_request = transient_callback_count();
    let pushed = pump(&mut runtime, 32);
    let named = runtime
        .tree()
        .element_with_key(&"named-leaf".into())
        .unwrap();
    let covered = pump(&mut runtime, 5032);
    let covered_value = controller.value();
    assert_eq!(pump(&mut runtime, 5048), 0);
    assert_eq!(controller.value(), covered_value);
    assert_eq!(
        runtime.tree().element_with_key(&"ticker-home".into()),
        Some(home)
    );
    assert!(!runtime.frame_requested());

    nav.pop().unwrap();
    assert!(runtime.frame_requested());
    assert_eq!(
        runtime.tree().element_with_key(&"named-leaf".into()),
        Some(named)
    );
    let pop_after_request = transient_callback_count();
    let popping = pump(&mut runtime, 5064);
    let uncovered = pump(&mut runtime, 10_064);
    assert_eq!(pump(&mut runtime, 10_080), 1);
    assert_ne!(controller.value(), covered_value);
    assert_eq!(
        runtime.tree().element_with_key(&"ticker-home".into()),
        Some(home)
    );
    assert!(
        runtime
            .tree()
            .element_with_key(&"named-leaf".into())
            .is_none()
    );
    let counts = [
        push_after_request,
        pushed,
        covered,
        pop_after_request,
        popping,
        uncovered,
    ];
    // Pinned Flutter schedules during push/pop itself. Native applies route
    // changes on the outlet's next presented frame; the active and settled
    // phases have the same ticker counts, while the request-time counts differ.
    assert_eq!(counts, [1, 2, 0, 0, 2, 1]);
    controller.dispose();
}

#[test]
fn admitting_an_animated_route_requests_a_frame_from_an_idle_outlet() {
    let bounds = Constraints::tight(SIZE);
    let now = Instant::now();
    let at = |millis| now + Duration::from_millis(millis);
    let nav = Navigator::new();
    nav.push_page(Page::new("/", SizedBox::expand()));
    let mut runtime = Runtime::new(SizedBox::expand().into()).unwrap();
    let outlet = Rc::new(RefCell::new(RouteOutlet::new(
        &nav,
        &runtime.spawner().scope(),
    )));
    runtime
        .register_builder(runtime.tree().root().unwrap(), {
            let outlet = outlet.clone();
            move || {
                SizedBox::expand()
                    .child(Directionality::new(
                        TextDirection::Ltr,
                        outlet.borrow().widget(),
                    ))
                    .into()
            }
        })
        .unwrap();
    runtime.run_frame_at(bounds, at(0)).unwrap();
    RouteOutlet::attach(&outlet, &mut runtime).unwrap();
    let pump = |runtime: &mut Runtime, millis| {
        RouteOutlet::present_frame_at(&outlet, runtime, bounds, at(millis)).unwrap();
    };
    pump(&mut runtime, 16);
    pump(&mut runtime, 32);
    assert!(!runtime.frame_requested());
    assert_eq!(transient_callback_count(), 0);
    let mut other = Runtime::new(SizedBox::expand().into()).unwrap();
    other.run_frame_at(bounds, at(32)).unwrap();
    assert!(!other.frame_requested());

    let duration = Duration::from_millis(300);
    nav.push_page(
        Page::new("/next", Text::new("next")).transition(RouteTransition::Animated(
            RouteAnimation::new(duration, duration, |_, _, child| child),
        )),
    );
    assert!(outlet.borrow().needs_frame(), "the mounted scene is stale");
    assert!(
        runtime.frame_requested(),
        "push must wake an idle frame driver"
    );
    assert!(
        !other.frame_requested(),
        "the route belongs to the first runtime"
    );
    assert_eq!(
        transient_callback_count(),
        0,
        "no synthetic ticker was queued"
    );
    pump(&mut runtime, 48);
    pump(&mut runtime, 548);
    pump(&mut runtime, 564);
    assert!(!runtime.frame_requested());

    nav.pop().unwrap();
    assert!(outlet.borrow().needs_frame());
    assert!(
        runtime.frame_requested(),
        "pop must wake an idle frame driver"
    );
    pump(&mut runtime, 580);
    pump(&mut runtime, 1080);
    pump(&mut runtime, 1096);
    assert!(!runtime.frame_requested());

    // A rejected request makes no progress and must not spin the driver.
    use incular_navigation::{OverlayEntry, Route};
    use incular_runtime::OutletError;
    outlet.borrow_mut().set_host_overlay_routes(false);
    nav.push(Route::new("/unsupported", SizedBox::expand()).overlay(Vec::<OverlayEntry>::new()));
    assert!(runtime.frame_requested());
    assert!(matches!(
        RouteOutlet::present_frame_at(&outlet, &mut runtime, bounds, at(1112)),
        Err(OutletError::UnsupportedPresentation { .. })
    ));
    assert!(!runtime.frame_requested());
    nav.pop().unwrap();
    assert!(runtime.frame_requested());
    pump(&mut runtime, 1128);
    assert!(!runtime.frame_requested());
}

struct DeferredTickers {
    provider: incular_animation::TickerProvider,
    count_at_disposal: usize,
    controllers: OnceCell<Vec<AnimationController>>,
    created: Rc<Cell<usize>>,
    dropped: Rc<Cell<usize>>,
}

impl Drop for DeferredTickers {
    fn drop(&mut self) {
        if self.count_at_disposal != 0 {
            for controller in self.controllers.get_or_init(|| {
                self.created.set(self.count_at_disposal);
                (0..self.count_at_disposal)
                    .map(|_| {
                        AnimationController::without_duration()
                            .with_vsync_provider(&self.provider)
                            .unwrap()
                    })
                    .collect()
            }) {
                controller.dispose();
            }
        }
        self.provider.dispose().unwrap();
        self.dropped.set(self.dropped.get() + 1);
    }
}

fn verify_mount_lifetime_without_running_tickers(single: bool, count_at_disposal: usize) {
    use incular_animation::TickerProvider;

    let provider = if single {
        TickerProvider::single("DeferredTickers")
    } else {
        TickerProvider::multiple("DeferredTickers")
    };
    let created = Rc::new(Cell::new(0));
    let dropped = Rc::new(Cell::new(0));
    let owner = Rc::new(DeferredTickers {
        provider,
        count_at_disposal,
        controllers: OnceCell::new(),
        created: created.clone(),
        dropped: dropped.clone(),
    });
    let weak = Rc::downgrade(&owner);
    let child: Widget = Builder::new(move |context| {
        TickerMode::apply_to_provider(context, &owner.provider);
        assert!(
            owner.controllers.get().is_none(),
            "must remain lazy in build"
        );
        SizedBox::shrink().into()
    })
    .into();
    assert!(!format!("{child:?}").is_empty());
    let bounds = Constraints::tight(SIZE);
    let now = Instant::now();
    let mut runtime = Runtime::new(SizedBox::expand().child(child).into()).unwrap();
    runtime.run_frame_at(bounds, now).unwrap();
    assert_eq!(transient_callback_count(), 0);
    assert_eq!(created.get(), 0);
    assert_eq!(dropped.get(), 0);

    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root, SizedBox::expand().into())
        .unwrap();
    runtime
        .run_frame_at(bounds, now + Duration::from_millis(16))
        .unwrap();
    assert!(
        weak.upgrade().is_none(),
        "unmount must release the retained closure"
    );
    assert_eq!(created.get(), count_at_disposal);
    assert_eq!(dropped.get(), 1);
    assert_eq!(transient_callback_count(), 0);
}

#[test]
fn an_unused_mounted_ticker_owner_releases_without_scheduling_any_frames() {
    verify_mount_lifetime_without_running_tickers(true, 0);
}

#[test]
fn lazy_single_and_multiple_controllers_can_first_be_created_and_disposed_at_unmount() {
    for (single, count) in [(true, 1), (false, 1), (false, 2)] {
        verify_mount_lifetime_without_running_tickers(single, count);
    }
}

#[test]
fn unmounting_a_subtree_that_owns_running_tickers_drops_its_scheduler_callbacks() {
    for count in [1, 2] {
        let bounds = Constraints::tight(SIZE);
        let now = Instant::now();
        let mut runtime = Runtime::new(SizedBox::expand().into()).unwrap();
        let root = runtime.tree().root().unwrap();
        runtime.run_frame_at(bounds, now).unwrap();
        let controllers = (0..count)
            .map(|_| AnimationController::new(Duration::from_secs(1)).with_vsync())
            .collect::<Vec<_>>();
        let child = Column::new(controllers.iter().map(ticking));
        runtime
            .schedule_update(root, SizedBox::expand().child(child).into())
            .unwrap();
        runtime
            .run_frame_at(bounds, now + Duration::from_millis(16))
            .unwrap();
        for controller in &controllers {
            let _ = controller.repeat(now + Duration::from_millis(16), false);
        }
        runtime
            .run_frame_at(bounds, now + Duration::from_millis(32))
            .unwrap();
        assert_eq!(transient_callback_count(), count);
        drop(controllers);
        runtime
            .schedule_update(root, SizedBox::expand().into())
            .unwrap();
        runtime
            .run_frame_at(bounds, now + Duration::from_millis(48))
            .unwrap();
        assert_eq!(transient_callback_count(), 0);
    }
}

/// navigator_test.dart:3290
#[test]
fn wrapping_ticker_mode_mutes_a_real_route_then_delivers_one_tick_per_frame() {
    use incular_widgets::Stack;

    let bounds = Constraints::tight(SIZE);
    let now = Instant::now();
    let controller = AnimationController::new(Duration::from_secs(20)).with_vsync();
    let navigator = Navigator::new();
    navigator.push_page(Page::new(
        "root",
        ticking(&controller).with_key("retained route ticker"),
    ));
    let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
    let outlet = Rc::new(RefCell::new(RouteOutlet::new(
        &navigator,
        &runtime.spawner().scope(),
    )));
    let root = runtime.tree().root().unwrap();
    let scene = |enabled, outlet: &Rc<RefCell<RouteOutlet>>| {
        Widget::from(Stack::new([TickerMode::new(
            enabled,
            outlet.borrow().widget(),
        )]))
    };
    runtime
        .register_builder(root, {
            let outlet = outlet.clone();
            move || scene(false, &outlet)
        })
        .unwrap();
    runtime.run_frame_at(bounds, now).unwrap();
    RouteOutlet::attach(&outlet, &mut runtime).unwrap();
    let draw = |runtime: &mut Runtime, elapsed| {
        RouteOutlet::present_frame_at(&outlet, runtime, bounds, now + elapsed).unwrap();
    };
    draw(&mut runtime, Duration::from_millis(1));
    let key = "retained route ticker".into();
    let retained = runtime.tree().element_with_key(&key).unwrap();
    let _run = controller.repeat(now + Duration::from_millis(1), false);
    let ticks = Rc::new(Cell::new(0));
    controller.add_listener({
        let ticks = ticks.clone();
        move |_| ticks.set(ticks.get() + 1)
    });

    assert_eq!(ticks.get(), 0);
    for seconds in 1..=4 {
        draw(&mut runtime, Duration::from_secs(seconds));
        assert_eq!(ticks.get(), 0);
    }
    runtime.schedule_update(root, scene(true, &outlet)).unwrap();
    draw(&mut runtime, Duration::from_millis(4001));
    assert_eq!(ticks.get(), 0, "enabling only schedules the next tick");
    assert_eq!(runtime.tree().element_with_key(&key), Some(retained));
    for seconds in 5..=8 {
        draw(&mut runtime, Duration::from_secs(seconds));
        assert_eq!(ticks.get(), seconds - 4);
    }
    controller.dispose();
}

#[test]
fn a_mounted_single_ticker_owner_reports_its_second_controller_creation() {
    use incular_animation::{TickerProvider, TickerProviderErrorKind};
    use incular_core::DiagnosticLevel;

    let provider = TickerProvider::single("_SingleTickerCreateMultipleTickerState");
    let controllers = Rc::new(OnceCell::new());
    let error = Rc::new(OnceCell::new());
    let widget = Builder::new({
        let provider = provider.clone();
        let controllers = controllers.clone();
        let error = error.clone();
        move |context| {
            TickerMode::apply_to_provider(context, &provider);
            controllers.get_or_init(|| {
                let first = AnimationController::new(Duration::from_secs(1))
                    .with_vsync_provider(&provider)
                    .unwrap();
                let second = AnimationController::new(Duration::from_secs(1))
                    .with_vsync_provider(&provider)
                    .err()
                    .expect("the second allocation is rejected");
                assert!(error.set(second).is_ok());
                first
            });
            SizedBox::expand().into()
        }
    });
    let mut runtime = Runtime::new(widget.into()).unwrap();
    runtime.run_frame(Constraints::tight(SIZE)).unwrap();
    let error = error.get().unwrap();
    assert_eq!(error.kind(), TickerProviderErrorKind::SingleUse);
    let parts = error.diagnostic().diagnostics();
    assert_eq!(parts.len(), 3);
    assert_eq!(
        parts[0].as_str(),
        "_SingleTickerCreateMultipleTickerState is a SingleTickerProviderStateMixin but multiple tickers were created."
    );
    assert_eq!(
        parts[1].as_str(),
        "A SingleTickerProviderStateMixin can only be used as a TickerProvider once."
    );
    assert_eq!(parts[2].level(), DiagnosticLevel::Hint);
    assert_eq!(
        parts[2].as_str(),
        "If a State is used for multiple AnimationController objects, or if it is passed to other objects and those objects might use it more than one time in total, then instead of mixing in a SingleTickerProviderStateMixin, use a regular TickerProviderStateMixin."
    );
    #[cfg(debug_assertions)]
    assert_eq!(
        error.diagnostic().to_string_deep(),
        concat!(
            "FlutterError\n",
            "   _SingleTickerCreateMultipleTickerState is a\n",
            "   SingleTickerProviderStateMixin but multiple tickers were created.\n",
            "   A SingleTickerProviderStateMixin can only be used as a\n",
            "   TickerProvider once.\n",
            "   If a State is used for multiple AnimationController objects, or\n",
            "   if it is passed to other objects and those objects might use it\n",
            "   more than one time in total, then instead of mixing in a\n",
            "   SingleTickerProviderStateMixin, use a regular\n",
            "   TickerProviderStateMixin.\n",
        ),
    );
    assert_eq!(provider.live_ticker_count(), 1);
    controllers.get().unwrap().dispose();
    provider.dispose().unwrap();
}

#[cfg(debug_assertions)]
fn diagnostic_prefix_with_stable_ticker_ids(text: &str, lines: usize) -> String {
    let mut result = String::new();
    for line in text.lines().take(lines) {
        if let Some((prefix, suffix)) = line.split_once('#')
            && suffix
                .as_bytes()
                .get(..5)
                .is_some_and(|bytes| bytes.iter().all(u8::is_ascii_hexdigit))
        {
            result.push_str(prefix);
            result.push_str("#00000");
            result.push_str(&suffix[5..]);
        } else {
            result.push_str(line);
        }
        result.push('\n');
    }
    result
}

#[test]
fn mounted_provider_disposal_reports_the_active_controller_without_stopping_it() {
    use incular_animation::{TickerProvider, TickerProviderErrorKind};
    use incular_core::DiagnosticLevel;

    for (owner_name, single, count, owner_data, ticker_type) in [
        ("_SingleTickerTestState", true, 1, "ticker active", "Ticker"),
        (
            "_MultipleTickerTestState",
            false,
            2,
            "tickers: tracking 2 tickers",
            "_WidgetTicker",
        ),
    ] {
        let provider = if single {
            TickerProvider::single(owner_name)
        } else {
            TickerProvider::multiple(owner_name)
        };
        let controllers = Rc::new(OnceCell::new());
        let widget = Builder::new({
            let provider = provider.clone();
            let controllers = controllers.clone();
            move |context| {
                TickerMode::apply_to_provider(context, &provider);
                controllers.get_or_init(|| {
                    (0..count)
                        .map(|_| {
                            AnimationController::new(Duration::from_secs(1))
                                .with_vsync_provider(&provider)
                                .unwrap()
                        })
                        .collect::<Vec<_>>()
                });
                SizedBox::expand().into()
            }
        });
        let mut runtime = Runtime::new(widget.into()).unwrap();
        let now = Instant::now();
        runtime.run_frame_at(Constraints::tight(SIZE), now).unwrap();
        let controllers = controllers.get().unwrap();
        let _run = controllers[0].repeat(now, false);
        assert_eq!(transient_callback_count(), 1);
        let error = provider.dispose().unwrap_err();
        let parts = error.diagnostic().diagnostics();
        assert_eq!(error.kind(), TickerProviderErrorKind::ActiveTicker);
        assert_eq!(parts.len(), 4);
        assert!(parts[0].as_str().starts_with(&format!("{owner_name}#")));
        assert!(parts[0].as_str().ends_with(&format!(
            "({owner_data}) was disposed with an active Ticker."
        )));
        let mixin = if single {
            "SingleTickerProviderStateMixin"
        } else {
            "TickerProviderStateMixin"
        };
        let requirement = if single {
            "The Ticker must be disposed"
        } else {
            "All Tickers must be disposed"
        };
        assert_eq!(
            parts[1].as_str(),
            format!(
                "{owner_name} created a Ticker via its {mixin}, but at the time dispose() was called on the mixin, that Ticker was still active. {requirement} before calling super.dispose()."
            )
        );
        assert_eq!(parts[2].level(), DiagnosticLevel::Hint);
        assert_eq!(
            parts[2].as_str(),
            "Tickers used by AnimationControllers should be disposed by calling dispose() on the AnimationController itself. Otherwise, the ticker will leak."
        );
        assert!(parts[3].as_str().starts_with(&format!(
            "The offending ticker was:\n{ticker_type}(created by {owner_name}#"
        )));
        assert_eq!(
            parts[3].to_diagnostics_node().node_type(),
            "DiagnosticsProperty<Ticker>"
        );
        #[cfg(debug_assertions)]
        assert!(
            parts[3]
                .as_str()
                .contains("The stack trace when the Ticker was actually created was:")
        );

        #[cfg(debug_assertions)]
        {
            let expected = if single {
                concat!(
                    "FlutterError\n",
                    "   _SingleTickerTestState#00000(ticker active) was disposed with an\n",
                    "   active Ticker.\n",
                    "   _SingleTickerTestState created a Ticker via its\n",
                    "   SingleTickerProviderStateMixin, but at the time dispose() was\n",
                    "   called on the mixin, that Ticker was still active. The Ticker\n",
                    "   must be disposed before calling super.dispose().\n",
                    "   Tickers used by AnimationControllers should be disposed by\n",
                    "   calling dispose() on the AnimationController itself. Otherwise,\n",
                    "   the ticker will leak.\n",
                    "   The offending ticker was:\n",
                    "     Ticker(created by _SingleTickerTestState#00000)\n",
                    "     The stack trace when the Ticker was actually created was:\n",
                )
            } else {
                concat!(
                    "FlutterError\n",
                    "   _MultipleTickerTestState#00000(tickers: tracking 2 tickers) was\n",
                    "   disposed with an active Ticker.\n",
                    "   _MultipleTickerTestState created a Ticker via its\n",
                    "   TickerProviderStateMixin, but at the time dispose() was called on\n",
                    "   the mixin, that Ticker was still active. All Tickers must be\n",
                    "   disposed before calling super.dispose().\n",
                    "   Tickers used by AnimationControllers should be disposed by\n",
                    "   calling dispose() on the AnimationController itself. Otherwise,\n",
                    "   the ticker will leak.\n",
                    "   The offending ticker was:\n",
                    "     _WidgetTicker(created by _MultipleTickerTestState#00000)\n",
                )
            };
            assert_eq!(
                diagnostic_prefix_with_stable_ticker_ids(
                    &error.diagnostic().to_string_deep(),
                    expected.lines().count()
                ),
                expected
            );
        }
        assert_eq!(transient_callback_count(), 1);
        runtime
            .run_frame_at(Constraints::tight(SIZE), now + Duration::from_millis(250))
            .unwrap();
        assert_eq!(controllers[0].value(), 0.25);
        assert_eq!(provider.live_ticker_count(), count);
        for controller in controllers {
            controller.dispose();
        }
        provider.dispose().unwrap();
        assert_eq!(transient_callback_count(), 0);
    }
}

#[test]
fn neither_provider_formats_the_mounted_owner_during_allocation() {
    use incular_animation::TickerProvider;

    #[derive(Default)]
    struct OwnerState(Cell<usize>);
    impl std::fmt::Display for OwnerState {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            self.0.set(self.0.get() + 1);
            f.write_str("custom owner formatting")
        }
    }

    for single in [true, false] {
        let owner = Rc::new(OwnerState::default());
        let controllers = Rc::new(OnceCell::new());
        let widget = Builder::new({
            let owner = owner.clone();
            let controllers = controllers.clone();
            move |context| {
                controllers.get_or_init(|| {
                    let provider = if single {
                        TickerProvider::single_for(&*owner)
                    } else {
                        TickerProvider::multiple_for(&*owner)
                    };
                    TickerMode::apply_to_provider(context, &provider);
                    let count = if single { 1 } else { 2 };
                    let controllers = (0..count)
                        .map(|_| {
                            AnimationController::new(Duration::from_secs(1))
                                .with_vsync_provider(&provider)
                                .unwrap()
                        })
                        .collect::<Vec<_>>();
                    (provider, controllers)
                });
                SizedBox::expand().into()
            }
        });
        let mut runtime = Runtime::new(widget.into()).unwrap();
        runtime.run_frame(Constraints::tight(SIZE)).unwrap();
        assert_eq!(owner.0.get(), 0);
        let (provider, controllers) = controllers.get().unwrap();
        assert_eq!(provider.live_ticker_count(), controllers.len());
        for controller in controllers {
            controller.dispose();
        }
        provider.dispose().unwrap();
    }
}

#[test]
fn a_mounted_provider_follows_inherited_ticker_mode_without_recreating_its_controller() {
    use incular_animation::TickerProvider;

    let provider = TickerProvider::single("PolicyOwner");
    let controller = Rc::new(OnceCell::new());
    let owner: Widget = Builder::new({
        let provider = provider.clone();
        let controller = controller.clone();
        move |context| {
            TickerMode::apply_to_provider(context, &provider);
            controller.get_or_init(|| {
                AnimationController::new(Duration::from_secs(1))
                    .with_vsync_provider(&provider)
                    .unwrap()
            });
            SizedBox::expand().into()
        }
    })
    .into();
    let scene = |enabled| TickerMode::new(enabled, owner.clone()).into();
    let now = Instant::now();
    let bounds = Constraints::tight(SIZE);
    let mut runtime = Runtime::new(scene(false)).unwrap();
    runtime.run_frame_at(bounds, now).unwrap();
    let controller = controller.get().unwrap();
    let _run = controller.repeat(now, false);
    assert_eq!(transient_callback_count(), 0);
    assert_eq!(controller.value(), 0.);
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, scene(true)).unwrap();
    runtime
        .run_frame_at(bounds, now + Duration::from_millis(100))
        .unwrap();
    assert_eq!(provider.live_ticker_count(), 1);
    assert_eq!(transient_callback_count(), 1);
    runtime
        .run_frame_at(bounds, now + Duration::from_millis(300))
        .unwrap();
    assert!(controller.value() > 0.);

    runtime.schedule_update(root, scene(false)).unwrap();
    runtime
        .run_frame_at(bounds, now + Duration::from_millis(400))
        .unwrap();
    assert_eq!(transient_callback_count(), 0);
    let held = controller.value();
    runtime
        .run_frame_at(bounds, now + Duration::from_millis(500))
        .unwrap();
    assert_eq!(controller.value(), held);
    assert_eq!(provider.live_ticker_count(), 1);
    controller.dispose();
    provider.dispose().unwrap();
}
