//! WindowScope observes real application host state, independently per aspect.
use std::{cell::RefCell, rc::Rc};

use incular_config::Constraints;
use incular_core::{Size, time::Instant};
use incular_platform::{
    PhysicalSize, PlatformEvent, WindowEvent, WindowId, WindowLifecycle, WindowMetrics,
    WindowObservedState, WindowOptions,
};
use incular_runtime::{Application, Runtime};
use incular_widgets::{Builder, Column, SizedBox, WindowScope, WindowScopeData};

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
fn window_scope_supplies_native_identity_title_and_the_last_real_metrics() {
    let values = Rc::new(RefCell::new(Vec::<WindowScopeData>::new()));
    let mut app = Application::new_with_options(WindowOptions::new("Stub Window"), {
        let values = values.clone();
        move |_| {
            Builder::new({
                let values = values.clone();
                move |context| {
                    let state = WindowScope::of(context);
                    assert_eq!(WindowScope::maybe_of(context), Some(state.clone()));
                    assert_eq!(WindowScope::title_of(context), state.title);
                    assert_eq!(
                        WindowScope::maybe_title_of(context),
                        Some(state.title.clone())
                    );
                    assert_eq!(WindowScope::content_size_of(context), state.content_size);
                    assert_eq!(
                        WindowScope::maybe_content_size_of(context),
                        Some(state.content_size)
                    );
                    values.borrow_mut().push(state);
                    SizedBox::shrink().into()
                }
            })
            .into()
        }
    })
    .unwrap();
    let window = app.primary_window();
    frame(&mut app, window);
    let initial = values.take();
    assert_eq!(initial[0].id, app.window_handle(window).unwrap().id());
    assert_eq!(initial[0].title.as_ref(), "Stub Window");
    assert_eq!(initial[0].content_size, Size::ZERO);
    assert!(!initial[0].is_activated);

    app.handle_window_event(WindowEvent::platform(
        window,
        PlatformEvent::Metrics(WindowMetrics::new(PhysicalSize::new(640, 400), 2.)),
    ));
    frame(&mut app, window);
    let after = values.take();
    assert_eq!(after.last().unwrap().content_size, Size::new(320., 200.));
    assert_eq!(after.last().unwrap().id, window);
}

#[test]
fn native_activation_rebuilds_only_its_scope_reader() {
    let active = Rc::new(RefCell::new(Vec::new()));
    let titles = Rc::new(RefCell::new(Vec::new()));
    let mut app = Application::new_with_options(WindowOptions::new("Stub Window"), {
        let active = active.clone();
        let titles = titles.clone();
        move |_| {
            Column::new([
                Builder::new({
                    let active = active.clone();
                    move |context| {
                        active
                            .borrow_mut()
                            .push(WindowScope::is_activated_of(context));
                        SizedBox::shrink().into()
                    }
                }),
                Builder::new({
                    let titles = titles.clone();
                    move |context| {
                        titles.borrow_mut().push(WindowScope::title_of(context));
                        SizedBox::shrink().into()
                    }
                }),
            ])
            .into()
        }
    })
    .unwrap();
    let window = app.primary_window();
    frame(&mut app, window);
    assert_eq!(active.borrow().as_slice(), [false]);
    assert_eq!(titles.borrow().len(), 1);

    app.handle_window_event(WindowEvent::lifecycle(window, WindowLifecycle::Focused));
    frame(&mut app, window);
    assert_eq!(active.borrow().as_slice(), [false, true]);
    assert_eq!(titles.borrow().len(), 1);

    app.window_handle(window)
        .unwrap()
        .set_title("Updated window")
        .unwrap();
    let _ = app.take_native_window_commands();
    frame(&mut app, window);
    assert_eq!(active.borrow().as_slice(), [false, true]);
    let titles = titles.borrow();
    assert_eq!(titles.len(), 2);
    assert_eq!(titles[0].as_ref(), "Stub Window");
    assert_eq!(titles[1].as_ref(), "Updated window");
}

#[test]
fn optional_lookup_does_not_invent_a_window_for_a_detached_tree() {
    let mut runtime = Runtime::new(
        Builder::new(|context| {
            assert!(WindowScope::maybe_of(context).is_none());
            assert!(WindowScope::maybe_title_of(context).is_none());
            assert!(WindowScope::maybe_is_activated_of(context).is_none());
            assert!(WindowScope::maybe_is_minimized_of(context).is_none());
            assert!(WindowScope::maybe_is_maximized_of(context).is_none());
            assert!(WindowScope::maybe_is_fullscreen_of(context).is_none());
            SizedBox::shrink().into()
        })
        .into(),
    )
    .unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(40., 30.)))
        .unwrap();
}

#[test]
fn scope_window_flags_follow_observed_state_not_requested_operations() {
    let values = Rc::new(RefCell::new(Vec::new()));
    let mut app = Application::new({
        let values = values.clone();
        move |_| {
            Builder::new({
                let values = values.clone();
                move |context| {
                    values.borrow_mut().push([
                        WindowScope::is_minimized_of(context),
                        WindowScope::is_maximized_of(context),
                        WindowScope::is_fullscreen_of(context),
                    ]);
                    SizedBox::shrink().into()
                }
            })
            .into()
        }
    })
    .unwrap();
    let window = app.primary_window();
    frame(&mut app, window);
    assert_eq!(values.take(), [[false, false, false]]);
    app.window_handle(window)
        .unwrap()
        .set_minimized(true)
        .unwrap();
    let _ = app.take_native_window_commands();
    frame(&mut app, window);
    assert!(values.borrow().is_empty());

    app.handle_window_event(WindowEvent::state_changed(
        window,
        WindowObservedState {
            minimized: Some(true),
            maximized: Some(true),
            fullscreen: Some(false),
            ..WindowObservedState::default()
        },
    ));
    frame(&mut app, window);
    assert_eq!(values.take(), [[true, true, false]]);
}

#[test]
fn optional_window_modes_only_rebuild_for_their_native_acknowledgments() {
    use incular_widgets::BuildContext;

    type Reads = Rc<RefCell<Vec<Option<bool>>>>;
    fn reader(reads: Reads, read: impl Fn(&BuildContext<'_>) -> Option<bool> + 'static) -> Builder {
        Builder::new(move |context| {
            reads.borrow_mut().push(read(context));
            SizedBox::shrink().into()
        })
    }

    let modes: [Reads; 3] = std::array::from_fn(|_| Reads::default());
    let mut app = Application::new({
        let modes = modes.clone();
        move |_| {
            Column::new([
                reader(modes[0].clone(), WindowScope::maybe_is_minimized_of),
                reader(modes[1].clone(), WindowScope::maybe_is_maximized_of),
                reader(modes[2].clone(), WindowScope::maybe_is_fullscreen_of),
            ])
            .into()
        }
    })
    .unwrap();
    let window = app.primary_window();
    frame(&mut app, window);
    for mode in &modes {
        assert_eq!(mode.take(), [Some(false)]);
    }

    let mut state = WindowObservedState {
        minimized: Some(false),
        maximized: Some(false),
        fullscreen: Some(false),
        ..WindowObservedState::default()
    };
    for changed in 0..modes.len() {
        // The event contains the complete known state, not a changed-field patch.
        match changed {
            0 => state.minimized = Some(true),
            1 => state.maximized = Some(true),
            _ => state.fullscreen = Some(true),
        }
        app.handle_window_event(WindowEvent::state_changed(window, state));
        frame(&mut app, window);
        for (index, mode) in modes.iter().enumerate() {
            let updates = mode.take();
            if index == changed {
                assert_eq!(updates, [Some(true)]);
            } else {
                assert!(updates.is_empty(), "unrelated mode {index} rebuilt");
            }
        }
    }
}
