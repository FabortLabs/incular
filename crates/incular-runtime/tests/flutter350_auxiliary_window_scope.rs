//! Real initialization, acknowledgement and isolation at Incular's native
//! auxiliary-window boundary. `flutter350_window_kinds` covers the dialog,
//! tooltip, popup and satellite kinds.

use std::{cell::RefCell, rc::Rc};

use incular_config::{Constraints, RuntimeEnvironment};
use incular_core::{Color, Size, time::Instant};
use incular_platform::{
    PhysicalSize, PlatformEvent, WindowEvent, WindowId, WindowLifecycle, WindowMetrics,
    WindowObservedState, WindowOperation, WindowOptions,
};
use incular_runtime::{Application, NativeWindowCommand};
use incular_widgets::{
    Builder, Column, SizedBox, View, ViewAnchor, ViewAnchorController, ViewController, ViewId,
    ViewMetrics, Widget, WindowScope, WindowScopeData,
};

type Reads = Rc<RefCell<Vec<(usize, WindowScopeData)>>>;

fn frame(app: &mut Application, window: WindowId, size: Size) {
    app.run_window_frame_at(window, Constraints::tight(size), Instant::now())
        .unwrap()
        .unwrap();
}

#[test]
fn separate_auxiliary_windows_read_their_own_host_acknowledgments_and_destruction() {
    let snapshots = Reads::default();
    let controls = Rc::new(RefCell::new(Vec::<ViewAnchorController>::new()));
    let opens = [
        (72, "Stub Window"),
        (88, ""),
        (104, ""),
        (120, "Stub Satellite Window"),
    ];
    let mut app = Application::new_with_options(WindowOptions::new("Parent"), {
        let snapshots = snapshots.clone();
        let controls = controls.clone();
        move |context| {
            let mut hosts = controls.borrow_mut();
            if hosts.is_empty() {
                for (_, title) in opens {
                    hosts.push(ViewAnchorController::with_host(
                        context
                            .auxiliary_view_host(WindowOptions::new(title))
                            .unwrap(),
                    ));
                }
            }
            Column::new(opens.iter().enumerate().map(|(i, &(width, _))| {
                let report = snapshots.clone();
                let widget = Builder::new(move |context| {
                    let data = WindowScope::of(context);
                    assert_eq!(WindowScope::maybe_of(context), Some(data.clone()));
                    assert_eq!(WindowScope::content_size_of(context), data.content_size);
                    assert_eq!(
                        WindowScope::maybe_content_size_of(context),
                        Some(data.content_size)
                    );
                    assert_eq!(WindowScope::title_of(context), data.title);
                    assert_eq!(
                        WindowScope::maybe_title_of(context),
                        Some(data.title.clone())
                    );
                    assert_eq!(WindowScope::is_activated_of(context), data.is_activated);
                    assert_eq!(
                        WindowScope::maybe_is_activated_of(context),
                        Some(data.is_activated)
                    );
                    assert_eq!(WindowScope::is_minimized_of(context), data.is_minimized);
                    assert_eq!(
                        WindowScope::maybe_is_minimized_of(context),
                        Some(data.is_minimized)
                    );
                    assert_eq!(WindowScope::is_maximized_of(context), data.is_maximized);
                    assert_eq!(
                        WindowScope::maybe_is_maximized_of(context),
                        Some(data.is_maximized)
                    );
                    assert_eq!(WindowScope::is_fullscreen_of(context), data.is_fullscreen);
                    assert_eq!(
                        WindowScope::maybe_is_fullscreen_of(context),
                        Some(data.is_fullscreen)
                    );
                    assert_eq!(WindowScope::is_destroyed_of(context), data.is_destroyed);
                    assert_eq!(
                        WindowScope::maybe_is_destroyed_of(context),
                        Some(data.is_destroyed)
                    );
                    report.borrow_mut().push((i, data));
                    SizedBox::shrink().into()
                });
                let view = ViewController::new(
                    ViewId::new(1000 + i as u64),
                    ViewMetrics::new(width, 64, 1.),
                    RuntimeEnvironment::default(),
                );
                ViewAnchor::with_view(
                    View::with_controller(view, widget),
                    Widget::box_(Size::new(24., 24.), Color::WHITE),
                )
                .with_controller(hosts[i].clone())
            }))
            .into()
        }
    })
    .unwrap();

    let parent = app.primary_window();
    let _ = app.take_native_window_commands();
    frame(&mut app, parent, Size::new(300., 160.));
    let commands = app.take_native_window_commands();
    let children: Vec<_> = commands
        .iter()
        .filter_map(|command| match command {
            NativeWindowCommand::Create { window_id, options } => Some((
                *window_id,
                options.initial_logical_size,
                options.title.as_str(),
            )),
            _ => None,
        })
        .collect();
    assert_eq!(children.len(), 4);
    let mut ids = [parent; 4];
    for (i, (width, title)) in opens.into_iter().enumerate() {
        let predicted_size = Size::new(width as f32, 64.);
        let &(id, _, _) = children
            .iter()
            .find(|(_, size, observed_title)| *size == predicted_size && *observed_title == title)
            .expect("a real window command with the requested size and title");
        assert_ne!(id, parent);
        ids[i] = id;
        frame(&mut app, id, predicted_size);
    }
    assert_eq!(app.auxiliary_window_ids(parent).len(), 4);
    let first = snapshots.take();
    assert_eq!(first.len(), 4);
    for (i, observation) in first {
        assert_eq!(observation.id, ids[i]);
        assert_eq!(observation.content_size, Size::ZERO);
        assert_eq!(observation.title.as_ref(), opens[i].1);
        assert!(!observation.is_minimized);
        assert!(!observation.is_maximized);
        assert!(!observation.is_fullscreen);
        assert!(!observation.is_activated);
        assert!(!observation.is_destroyed);
    }

    let renamed = ids[0];
    for title in ["Updated dialog", ""] {
        app.window_handle(renamed)
            .unwrap()
            .set_title(title)
            .unwrap();
        let titles = app
            .take_native_window_commands()
            .into_iter()
            .filter_map(|command| match command {
                NativeWindowCommand::Operate(command) => match command.operation {
                    WindowOperation::SetTitle(title) => Some((command.window_id, title)),
                    _ => None,
                },
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(titles, [(renamed, title.to_owned())]);
        for id in ids {
            frame(&mut app, id, Size::new(72., 50.));
        }
        let updated = snapshots.take();
        assert_eq!(
            updated.len(),
            1,
            "a sibling rebuilt for another window's title"
        );
        assert_eq!(updated[0].0, 0);
        assert_eq!(updated[0].1.id, renamed);
        assert_eq!(updated[0].1.title.as_ref(), title);
    }

    for (slot, id) in ids.into_iter().enumerate() {
        for mode in 0..3 {
            // The pinned satellite fixture has no minimized getter case.
            if slot == 3 && mode == 0 {
                continue;
            }
            for active in [true, false] {
                let flags = std::array::from_fn::<_, 3, _>(|index| active && index == mode);
                let state = WindowObservedState {
                    minimized: Some(flags[0]),
                    maximized: Some(flags[1]),
                    fullscreen: Some(flags[2]),
                    ..WindowObservedState::default()
                };
                app.handle_window_event(WindowEvent::state_changed(id, state));
                for window in ids {
                    frame(&mut app, window, Size::new(72., 50.));
                }
                let changed = snapshots.take();
                assert_eq!(changed.len(), 1, "mode {mode} changed other windows");
                assert_eq!(changed[0].0, slot);
                let data = &changed[0].1;
                assert_eq!(data.id, id);
                assert_eq!(
                    [data.is_minimized, data.is_maximized, data.is_fullscreen],
                    flags
                );
                // Repeating the same acknowledged state should not rebuild
                // any of the optional or required scope readers.
                app.handle_window_event(WindowEvent::state_changed(id, state));
                frame(&mut app, id, Size::new(72., 50.));
                assert!(snapshots.take().is_empty());
            }
        }
    }

    let sizes = [
        (197, 121, 2., Size::new(98.5, 60.5)),
        (101, 75, 1., Size::new(101., 75.)),
        (144, 100, 2., Size::new(72., 50.)),
        (355, 210, 2., Size::new(177.5, 105.)),
    ];
    for (slot, (width, height, scale, expected)) in sizes.into_iter().enumerate() {
        let resized = ids[slot];
        app.handle_window_event(WindowEvent::platform(
            resized,
            PlatformEvent::Metrics(WindowMetrics::new(PhysicalSize::new(width, height), scale)),
        ));
        for id in ids {
            // The readers use acknowledged metrics, not these frame constraints.
            frame(&mut app, id, Size::new(72., 50.));
        }
        let updates = snapshots.take();
        assert_eq!(
            updates.len(),
            1,
            "metrics for {resized:?} rebuilt a sibling"
        );
        assert_eq!(updates[0].0, slot);
        assert_eq!(updates[0].1.id, resized);
        assert_eq!(updates[0].1.content_size, expected);
    }

    // An independent DPI change with the same logical dimensions does not
    // republish the unchanged content size.
    app.handle_window_event(WindowEvent::platform(
        ids[0],
        PlatformEvent::Metrics(WindowMetrics::new(PhysicalSize::new(394, 242), 4.)),
    ));
    for id in ids {
        frame(&mut app, id, Size::new(72., 50.));
    }
    assert!(snapshots.take().is_empty());

    let only = ids[2];
    app.handle_window_event(WindowEvent::lifecycle(only, WindowLifecycle::Focused));
    frame(&mut app, only, Size::new(72., 50.));
    let focused = snapshots.take();
    assert_eq!(focused.len(), 1);
    assert_eq!(focused[0].1.id, only);
    assert!(focused[0].1.is_activated);

    app.handle_window_event(WindowEvent::lifecycle(only, WindowLifecycle::Closed));
    frame(&mut app, only, Size::new(72., 50.));
    let closed = snapshots.take();
    assert_eq!(closed.len(), 1);
    assert_eq!(closed[0].1.id, only);
    assert!(closed[0].1.is_destroyed);
    assert!(!closed[0].1.is_activated);
}

#[test]
fn an_unsupported_auxiliary_host_rejects_the_side_view_but_keeps_its_local_anchor() {
    use incular_rendering::PaintCommand;
    use incular_runtime::Runtime;
    use incular_widgets::AuxiliaryViewError;

    let controller = ViewAnchorController::new();
    let local = Builder::new(|context| {
        assert!(WindowScope::maybe_of(context).is_none());
        Widget::box_(Size::new(20., 30.), Color::WHITE)
    });
    let side = View::new(
        ViewId::new(99),
        Builder::new(|_| panic!("an unsupported side view must not mount")),
    );
    let mut runtime = Runtime::new(
        ViewAnchor::with_view(side, local)
            .with_controller(controller.clone())
            .into(),
    )
    .unwrap();
    let (display, _) = runtime
        .run_frame(Constraints::loose(Size::new(100., 100.)))
        .unwrap();
    assert_eq!(
        controller.last_error(),
        Some(AuxiliaryViewError::Unsupported)
    );
    assert_eq!(controller.active_handle(), None);
    assert!(display.expanded().commands().iter().any(|command| matches!(
        command, PaintCommand::Rect { rect, color } if *color == Color::WHITE
            && rect.size == Size::new(20., 30.)
    )));
}

#[test]
fn required_window_scope_on_an_unhosted_root_reports_a_contained_build_failure() {
    use incular_core::FlutterError;
    use incular_rendering::PaintCommand;
    use incular_runtime::Runtime;
    use incular_widgets::{ColoredBox, LookupBoundary};

    let reported = Rc::new(RefCell::new(Vec::new()));
    FlutterError::with_error_handler(
        {
            let reported = reported.clone();
            move |details| {
                reported.borrow_mut().push((
                    details.summary().as_str().to_owned(),
                    details.to_diagnostics_node().properties()[0].to_string(),
                ));
            }
        },
        || {
            let failed = Widget::from(LookupBoundary::new(Builder::new(|context| {
                assert!(WindowScope::maybe_of(context).is_none());
                let _ = WindowScope::of(context);
                SizedBox::shrink().into()
            })));
            let other = ColoredBox::new(Color::WHITE, SizedBox::square(10.));
            let mut runtime = Runtime::new(Column::new([failed, other.into()]).into()).unwrap();
            let (paint, _) = runtime
                .run_frame(Constraints::loose(Size::new(100., 100.)))
                .unwrap();
            assert!(paint.expanded().commands().iter().any(|command| matches!(
                command,
                PaintCommand::Rect { rect, color } | PaintCommand::HardEdgeRect { rect, color }
                    if *color == Color::WHITE && rect.size == Size::new(10., 10.)
            )));
        },
    );
    let errors = reported.borrow();
    // The error box that replaces the scope is taller than the column, which
    // Flutter reports too.
    let [(message, context), (overflow, _)] = errors.as_slice() else {
        panic!("expected one contained scope failure, got {errors:?}");
    };
    assert!(
        overflow.starts_with("Column at ") && overflow.contains(" overflowed by "),
        "{overflow}"
    );
    assert_eq!(message, "WindowScope has no containing native window");
    assert!(context.contains("while building Builder"), "{context}");
}
