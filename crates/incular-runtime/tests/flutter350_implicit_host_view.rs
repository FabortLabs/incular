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
    assert_eq!(first.id, ViewId::PRIMARY);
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
    assert_eq!(data.id, ViewId::PRIMARY);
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
    assert_eq!(data.id, ViewId::PRIMARY);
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
