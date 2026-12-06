//! Native hosted roots receive a retained implicit view without an extra widget.
use std::{cell::RefCell, rc::Rc};

use incular_config::Constraints;
use incular_core::{Color, Size, time::Instant};
use incular_platform::{
    PhysicalSize, PlatformEvent, WindowEvent, WindowId, WindowLifecycle, WindowMetrics,
    WindowOptions,
};
use incular_runtime::{Application, Runtime};
use incular_widgets::{Builder, LookupBoundary, View, ViewData, ViewId, ViewLifecycle, Widget};

type Observations = Rc<RefCell<Vec<Option<ViewData>>>>;

fn hosted_id(window: WindowId) -> ViewId {
    ViewId::new((u64::from(window.generation()) << 32) | u64::from(window.index()))
}

fn observer(seen: Observations) -> Widget {
    Builder::new(move |context| {
        let data = View::maybe_of(context);
        if let Some(data) = data.as_ref() {
            assert_eq!(View::of(context), *data);
        }
        seen.borrow_mut().push(data);
        Widget::box_(Size::new(1., 1.), Color::WHITE)
    })
    .into()
}

fn frame(app: &mut Application, window: WindowId) {
    app.run_window_frame_at(
        window,
        Constraints::tight(Size::new(320., 200.)),
        Instant::now(),
    )
    .unwrap()
    .unwrap();
}

#[test]
fn a_native_application_supplies_both_view_lookups_on_the_first_build() {
    let seen = Observations::default();
    let mut app = Application::new({
        let seen = seen.clone();
        move |_| observer(seen.clone())
    })
    .unwrap();
    let window = app.primary_window();
    frame(&mut app, window);
    let first_build = seen.borrow();
    let first = first_build.first().unwrap().as_ref().unwrap();
    assert_eq!(first.id, hosted_id(window));
    let metrics = app.window_diagnostics(app.primary_window()).unwrap();
    assert_eq!(first.metrics.physical_width(), metrics.physical_size.width);
    assert_eq!(
        first.metrics.physical_height(),
        metrics.physical_size.height
    );
}

#[test]
fn pumping_an_adopted_root_rebinds_view_lookup_without_a_remount() {
    let seen = Observations::default();
    let mut runtime = Runtime::new(observer(seen.clone())).unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(320., 200.)))
        .unwrap();
    assert_eq!(seen.take(), [None]);
    let mut app = Application::from_runtime(runtime, |_| {});
    let window = app.primary_window();
    frame(&mut app, window);
    let after_pump = seen.take();
    let data = after_pump.last().unwrap().as_ref().unwrap();
    assert_eq!(data.id, hosted_id(window));
    assert_eq!(data.lifecycle, ViewLifecycle::Visible);

    let metrics = WindowMetrics::new(PhysicalSize::new(640, 400), 2.);
    app.handle_window_event(WindowEvent::platform(
        window,
        PlatformEvent::Metrics(metrics),
    ));
    app.handle_window_event(WindowEvent::lifecycle(window, WindowLifecycle::Focused));
    frame(&mut app, window);
    let after_events = seen.take();
    let data = after_events.last().unwrap().as_ref().unwrap();
    assert_eq!(data.id, hosted_id(window));
    assert_eq!(data.metrics.logical_size(), Size::new(320., 200.));
    assert!(data.focused);
    assert_eq!(data.lifecycle, ViewLifecycle::Focused);
}

#[test]
fn explicit_nested_views_override_the_host_and_lookup_boundaries_hide_it() {
    let seen_hidden = Observations::default();
    let mut app = Application::new({
        let seen = seen_hidden.clone();
        move |_| LookupBoundary::new(observer(seen.clone())).into()
    })
    .unwrap();
    let primary = app.primary_window();
    frame(&mut app, primary);
    assert!(seen_hidden.take().iter().all(Option::is_none));

    let seen = Observations::default();
    let window = app
        .open_window(
            WindowOptions::default(),
            View::new(ViewId::new(70), observer(seen.clone())).into(),
        )
        .unwrap()
        .id();
    frame(&mut app, window);
    let matching = seen.take();
    assert!(!matching.is_empty());
    assert!(matching.iter().all(|value| {
        value
            .as_ref()
            .is_some_and(|view| view.id == ViewId::new(70))
    }));
}

#[test]
fn a_reused_native_slot_produces_a_distinct_view_identity() {
    let mut app = Application::new(|_| Widget::box_(Size::new(1., 1.), Color::WHITE)).unwrap();
    let first = Observations::default();
    let old = app
        .open_window(WindowOptions::default(), observer(first.clone()))
        .unwrap()
        .id();
    frame(&mut app, old);
    let old_view = first.take().into_iter().next().unwrap().unwrap().id;
    assert!(app.close_window(old));
    let next = Observations::default();
    let new = app
        .open_window(WindowOptions::default(), observer(next.clone()))
        .unwrap()
        .id();
    frame(&mut app, new);
    let new_view = next.take().into_iter().next().unwrap().unwrap().id;
    assert_eq!(old.index(), new.index());
    assert_ne!(old_view, new_view);
    assert_ne!(ViewId::PRIMARY, new_view);
}

#[test]
fn hosted_view_and_media_query_use_the_same_fractional_metrics_without_an_explicit_view() {
    use incular_config::RuntimeEnvironment;
    use incular_widgets::{Column, MediaQuery, SizedBox};

    let broad = Rc::new(RefCell::new(Vec::new()));
    let ratios = Rc::new(RefCell::new(Vec::new()));
    let override_ratios = Rc::new(RefCell::new(Vec::new()));
    let mut app = Application::new({
        let broad = broad.clone();
        let ratios = ratios.clone();
        let override_ratios = override_ratios.clone();
        move |_| {
            let broad = broad.clone();
            let ratios = ratios.clone();
            let override_ratios = override_ratios.clone();
            Column::new([
                Widget::from(Builder::new(move |context| {
                    let view = View::of(context);
                    let media = MediaQuery::of(context);
                    broad.borrow_mut().push((
                        view.id,
                        view.metrics.scale_factor(),
                        media.scale_factor,
                        media.viewport,
                    ));
                    SizedBox::shrink().into()
                })),
                Widget::from(Builder::new(move |context| {
                    ratios
                        .borrow_mut()
                        .push(MediaQuery::device_pixel_ratio_of(context));
                    SizedBox::shrink().into()
                })),
                Widget::from(MediaQuery::new(
                    RuntimeEnvironment {
                        scale_factor: 1.25,
                        ..Default::default()
                    },
                    Builder::new(move |context| {
                        override_ratios
                            .borrow_mut()
                            .push(MediaQuery::device_pixel_ratio_of(context));
                        SizedBox::shrink().into()
                    }),
                )),
            ])
            .into()
        }
    })
    .unwrap();
    let window = app.primary_window();
    let metrics = |width, height, density| {
        WindowEvent::platform(
            window,
            PlatformEvent::Metrics(WindowMetrics::new(
                PhysicalSize::new(width, height),
                density,
            )),
        )
    };
    app.handle_window_event(metrics(1100, 550, 2.75));
    frame(&mut app, window);
    assert_eq!(
        *broad.borrow(),
        [(hosted_id(window), 2.75, 2.75, Size::new(400., 200.))]
    );
    assert_eq!(*ratios.borrow(), [2.75]);
    assert_eq!(*override_ratios.borrow(), [1.25]);

    app.handle_window_event(metrics(1375, 550, 2.75));
    frame(&mut app, window);
    assert_eq!(
        broad.borrow().last(),
        Some(&(hosted_id(window), 2.75, 2.75, Size::new(500., 200.)))
    );
    assert_eq!(
        *ratios.borrow(),
        [2.75],
        "a size-only change does not notify DPR readers"
    );
    assert_eq!(*override_ratios.borrow(), [1.25]);

    app.handle_window_event(metrics(1000, 400, 2.0));
    frame(&mut app, window);
    assert_eq!(
        broad.borrow().last(),
        Some(&(hosted_id(window), 2.0, 2.0, Size::new(500., 200.)))
    );
    assert_eq!(*ratios.borrow(), [2.75, 2.0]);
    assert_eq!(*override_ratios.borrow(), [1.25]);
}

/// widgets/view_test.dart:18. Separate root registration from the first
/// descendant build rather than assuming either host runs them synchronously.
#[test]
fn starting_an_application_resolves_its_view_only_when_the_first_build_runs() {
    let seen = Observations::default();
    let mut app = Application::new_with_options(
        WindowOptions {
            initial_logical_size: Size::new(120., 80.),
            ..WindowOptions::new("Initial view scope")
        },
        {
            let seen = seen.clone();
            move |_| observer(seen.clone())
        },
    )
    .unwrap();
    let primary = app.primary_window();
    assert!(
        seen.borrow().is_empty(),
        "no descendant has built at registration"
    );

    app.handle_window_event(WindowEvent::platform(
        primary,
        PlatformEvent::Metrics(WindowMetrics::new(PhysicalSize::new(640, 400), 2.)),
    ));
    assert!(seen.borrow().is_empty(), "metrics do not run widget code");
    frame(&mut app, primary);
    let ready = seen.take();
    let [Some(first)] = ready.as_slice() else {
        panic!("one hosted first build, got {ready:?}");
    };
    assert_eq!(first.id, hosted_id(primary));
    assert_eq!(first.metrics.physical_width(), 640);
    assert_eq!(first.metrics.physical_height(), 400);
    assert_eq!(first.metrics.scale_factor(), 2.);
    assert_eq!(first.metrics.logical_size(), Size::new(320., 200.));
    frame(&mut app, primary);
    assert!(
        seen.borrow().is_empty(),
        "a quiet frame does not republish the view"
    );
}
