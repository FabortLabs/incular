//! Exercises ViewAnchor through the actual application/native command boundary.
use std::{cell::RefCell, rc::Rc};

use incular_config::{Constraints, RuntimeEnvironment};
use incular_core::{Color, Size, time::Instant};
use incular_platform::{
    PhysicalSize, PlatformEvent, WindowEvent, WindowFocusDirection, WindowFocusEvent, WindowId,
    WindowLifecycle, WindowMetrics, WindowOperation, WindowOptions,
};
use incular_runtime::{Application, NativeWindowCommand, Signal};
use incular_widgets::{
    Builder, Column, Focus, FocusNode, View, ViewAnchor, ViewAnchorController, ViewController,
    ViewId, ViewLifecycle, ViewMetrics, Widget,
};

fn native_activation_targets(commands: &[NativeWindowCommand]) -> Vec<WindowId> {
    commands
        .iter()
        .filter_map(|command| match command {
            NativeWindowCommand::Operate(command)
                if matches!(command.operation, WindowOperation::RequestFocus) =>
            {
                Some(command.window_id)
            }
            _ => None,
        })
        .collect()
}

fn frame(app: &mut Application, window: WindowId, size: Size) {
    app.run_window_frame_at(window, Constraints::tight(size), Instant::now())
        .unwrap()
        .unwrap();
}

#[test]
fn an_anchored_view_creates_a_real_window_and_activates_only_that_native_window() {
    let parent_size = Size::new(250., 150.);
    let visible = Signal::new(true);
    let child_focus = FocusNode::new();
    let parent_focus = FocusNode::new();
    let child_host_seen = Rc::new(RefCell::new(Vec::new()));
    let view = ViewController::new(
        ViewId::new(931),
        ViewMetrics::new(60, 40, 1.),
        RuntimeEnvironment::default(),
    );
    let anchor: Rc<RefCell<Option<ViewAnchorController>>> = Rc::default();
    let mut app = Application::new({
        let visible = visible.clone();
        let view = view.clone();
        let anchor = anchor.clone();
        let child_focus = child_focus.clone();
        let parent_focus = parent_focus.clone();
        let child_host_seen = child_host_seen.clone();
        let side_child: Widget = Focus::new(Builder::new(move |context| {
            child_host_seen.borrow_mut().push(View::of(context).id);
            Widget::box_(Size::new(20., 20.), Color::WHITE)
        }))
        .node(child_focus)
        .into();
        move |context| {
            let local: Widget = Focus::new(Widget::box_(parent_size, Color::BLACK))
                .node(parent_focus.clone())
                .into();
            if !visible.get() {
                return Column::new([local]).into();
            }
            let mut slot = anchor.borrow_mut();
            let controller = slot.get_or_insert_with(|| {
                ViewAnchorController::with_host(
                    context
                        .auxiliary_view_host(WindowOptions::new("side view"))
                        .unwrap(),
                )
            });
            let anchor: Widget = ViewAnchor::with_view(
                View::with_controller(view.clone(), side_child.clone()),
                local,
            )
            .with_controller(controller.clone())
            .into();
            Column::new([anchor]).into()
        }
    })
    .unwrap();
    let parent = app.primary_window();
    let _ = app.take_native_window_commands();
    frame(&mut app, parent, parent_size);
    let native = app.take_native_window_commands();
    let added: Vec<_> = native
        .iter()
        .filter_map(|command| match command {
            NativeWindowCommand::Create { window_id, options } => Some((*window_id, options)),
            _ => None,
        })
        .collect();
    assert_eq!(added.len(), 1);
    let (child, options) = added[0];
    assert_ne!(child, parent);
    assert_eq!(options.title, "side view");
    assert_eq!(options.initial_logical_size, Size::new(60., 40.));
    assert_eq!(app.active_window_ids(), [parent, child]);
    assert_eq!(app.auxiliary_window_ids(parent), [child]);
    frame(&mut app, child, Size::new(60., 40.));
    assert!(!child_host_seen.borrow().is_empty());
    assert!(
        child_host_seen
            .borrow()
            .iter()
            .all(|id| *id == ViewId::new(931))
    );
    assert!(!view.data().focused);
    let _ = app.take_native_window_commands();

    child_focus.request_focus();
    frame(&mut app, child, Size::new(60., 40.));
    assert!(child_focus.has_primary_focus());
    let commands = app.take_native_window_commands();
    assert_eq!(
        native_activation_targets(&commands),
        [child],
        "no activation for the surrounding view",
    );
    assert!(!view.data().focused, "a request is not an acknowledgment");

    app.handle_window_event(WindowEvent::focus(WindowFocusEvent {
        window_id: child,
        focused: true,
        direction: WindowFocusDirection::Forward,
    }));
    assert!(view.data().focused);
    assert_eq!(view.data().lifecycle, ViewLifecycle::Focused);

    // An explicit request in the surrounding view must take native focus
    // away from the nested window, without requesting child focus again.
    parent_focus.request_focus();
    frame(&mut app, parent, parent_size);
    assert!(parent_focus.has_primary_focus());
    assert_eq!(
        native_activation_targets(&app.take_native_window_commands()),
        [parent]
    );

    // The parent retains its logical node while waiting; do not make a
    // second activation request if the same action repeats before ack.
    parent_focus.request_focus();
    frame(&mut app, parent, parent_size);
    assert!(native_activation_targets(&app.take_native_window_commands()).is_empty());

    for (window, focused) in [
        (child, false),
        (parent, true),
        (parent, false),
        (child, true),
    ] {
        app.handle_window_event(WindowEvent::lifecycle(
            window,
            if focused {
                WindowLifecycle::Focused
            } else {
                WindowLifecycle::Unfocused
            },
        ));
    }
    assert!(
        parent_focus.has_primary_focus(),
        "local focus survives native blur"
    );
    let _ = app.take_native_window_commands();
    parent_focus.request_focus();
    frame(&mut app, parent, parent_size);
    assert_eq!(
        native_activation_targets(&app.take_native_window_commands()),
        [parent]
    );

    let metrics = WindowMetrics::new(PhysicalSize::new(120, 80), 2.);
    app.handle_window_event(WindowEvent::platform(
        child,
        PlatformEvent::Metrics(metrics),
    ));
    assert_eq!(view.data().metrics.physical_width(), 120);
    assert_eq!(view.data().metrics.logical_size(), Size::new(60., 40.));
    frame(&mut app, parent, parent_size);
    let commands = app.take_native_window_commands();
    assert!(!commands.iter().any(|command| matches!(
        command,
        NativeWindowCommand::Operate(command) if matches!(command.operation, WindowOperation::SetLogicalSize(_))
    )), "the platform's own resize is not echoed back");

    visible.set(false);
    frame(&mut app, parent, parent_size);
    let commands = app.take_native_window_commands();
    assert!(commands.iter().any(|command| matches!(
        command,
        NativeWindowCommand::Operate(command)
            if command.window_id == child && matches!(command.operation, WindowOperation::Close)
    )));
    assert_eq!(app.active_window_ids(), [parent]);
    assert!(app.auxiliary_window_ids(parent).is_empty());
    assert_eq!(anchor.borrow().as_ref().unwrap().active_handle(), None);
    assert!(!child_focus.has_primary_focus());
    assert_eq!(view.data().lifecycle, ViewLifecycle::Hidden);
}

#[test]
fn closing_the_owner_retires_its_children_but_leaves_unrelated_windows_alive() {
    let anchor: Rc<RefCell<Option<ViewAnchorController>>> = Rc::default();
    let mut app = Application::new({
        let anchor = anchor.clone();
        move |context| {
            let mut slot = anchor.borrow_mut();
            let controller = slot.get_or_insert_with(|| {
                ViewAnchorController::with_host(
                    context
                        .auxiliary_view_host(WindowOptions::default())
                        .unwrap(),
                )
            });
            ViewAnchor::with_view(
                View::new(
                    ViewId::new(44),
                    Widget::box_(Size::new(1., 1.), Color::BLACK),
                ),
                Widget::box_(Size::new(1., 1.), Color::WHITE),
            )
            .with_controller(controller.clone())
            .into()
        }
    })
    .unwrap();
    let parent = app.primary_window();
    frame(&mut app, parent, Size::new(250., 150.));
    let child = app.auxiliary_window_ids(parent)[0];
    let unrelated = app
        .open_window(
            WindowOptions::default(),
            Widget::box_(Size::new(1., 1.), Color::WHITE),
        )
        .unwrap()
        .id();
    assert_eq!(app.active_window_ids(), [parent, child, unrelated]);
    assert_eq!(app.auxiliary_window_ids(parent), [child]);
    assert!(app.auxiliary_window_ids(unrelated).is_empty());
    let _ = app.take_native_window_commands();

    assert!(app.close_window(parent));
    let native = app.take_native_window_commands();
    let closed: Vec<_> = native
        .iter()
        .filter_map(|command| match command {
            NativeWindowCommand::Operate(command)
                if matches!(command.operation, WindowOperation::Close) =>
            {
                Some(command.window_id)
            }
            _ => None,
        })
        .collect();
    assert_eq!(closed, [child, parent]);
    assert!(app.auxiliary_window_ids(parent).is_empty());
    assert_eq!(app.active_window_ids(), [unrelated]);
    assert!(!app.should_exit());
    assert!(!anchor.borrow().as_ref().unwrap().data().attached);
}

#[test]
fn default_desktop_host_updates_the_same_window_across_declarative_rebuilds() {
    use incular_rendering::PaintCommand;

    let color = Signal::new(Color::WHITE);
    let visible = Signal::new(true);
    let view = ViewController::new(
        ViewId::new(55),
        ViewMetrics::new(60, 40, 1.),
        RuntimeEnvironment::default(),
    );
    let mut app = Application::new({
        let color = color.clone();
        let visible = visible.clone();
        move |_| {
            let main = Widget::box_(Size::new(8., 8.), Color::BLACK);
            let content = if visible.get() {
                ViewAnchor::with_view(
                    View::with_controller(
                        view.clone(),
                        Widget::box_(Size::new(60., 40.), color.get()),
                    ),
                    main,
                )
                .into()
            } else {
                main
            };
            Column::new([content]).into()
        }
    })
    .unwrap();
    let parent = app.primary_window();
    frame(&mut app, parent, Size::new(250., 150.));
    let child = app.auxiliary_window_ids(parent)[0];
    assert_eq!(app.active_window_ids(), [parent, child]);
    let _ = app.take_native_window_commands();

    let revised = Color::rgba(29, 183, 91, 255);
    assert!(color.set(revised));
    frame(&mut app, parent, Size::new(250., 150.));
    assert_eq!(app.auxiliary_window_ids(parent), [child]);
    assert!(
        !app.take_native_window_commands()
            .iter()
            .any(|command| matches!(command, NativeWindowCommand::Create { .. }))
    );
    let (display, _) = app
        .run_window_frame_at(
            child,
            Constraints::tight(Size::new(60., 40.)),
            Instant::now(),
        )
        .unwrap()
        .unwrap();
    assert!(
        display.expanded().commands().iter().any(
            |command| matches!(command, PaintCommand::Rect { color, .. } if *color == revised)
        ),
        "side recorded commands: {:?}",
        display.expanded().commands(),
    );

    visible.set(false);
    frame(&mut app, parent, Size::new(250., 150.));
    let _ = app.take_native_window_commands();
    assert!(app.auxiliary_window_ids(parent).is_empty());
}

#[test]
fn a_detached_anchor_can_acquire_the_default_host_when_its_root_is_adopted() {
    use incular_runtime::Runtime;

    let descriptor = ViewAnchor::with_view(
        View::new(
            ViewId::new(78),
            Widget::box_(Size::new(1., 1.), Color::BLACK),
        ),
        Widget::box_(Size::new(1., 1.), Color::WHITE),
    );
    let controller = descriptor.controller();
    let mut detached = Runtime::new(descriptor.into()).unwrap();
    detached
        .run_frame(Constraints::tight(Size::new(120., 80.)))
        .unwrap();
    assert!(controller.active_handle().is_none());
    assert!(controller.data().last_error.is_some());

    let mut app = Application::from_runtime(detached, |_| {});
    let parent = app.primary_window();
    frame(&mut app, parent, Size::new(120., 80.));
    assert_eq!(app.auxiliary_window_ids(parent).len(), 1);
    assert!(controller.data().attached);
    assert!(controller.data().last_error.is_none());
}

#[test]
fn changing_an_opted_in_anchor_repositions_the_same_native_window() {
    use incular_core::{Offset, Rect};
    use incular_widgets::{WindowPositioner, WindowPositionerAnchor};

    let initial = Rect::from_origin_size(Offset::new(20., 30.), Size::new(12., 8.));
    let moved = Rect::from_origin_size(Offset::new(42., 19.), initial.size);
    let anchor = Signal::new(initial);
    let enable = Signal::new(true);
    let policy = WindowPositioner::default()
        .parent_anchor(WindowPositionerAnchor::BottomLeft)
        .child_anchor(WindowPositionerAnchor::TopLeft);
    let parent_size = Size::new(240., 160.);
    let child_size = Size::new(60., 40.);
    let mut app = Application::new({
        let anchor = anchor.clone();
        let enable = enable.clone();
        let associated = ViewController::new(
            ViewId::new(793),
            ViewMetrics::new(60, 40, 1.),
            RuntimeEnvironment::default(),
        );
        let retained_host = Rc::new(RefCell::new(None::<ViewAnchorController>));
        move |context| {
            let host = retained_host
                .borrow_mut()
                .get_or_insert_with(|| {
                    ViewAnchorController::with_host(
                        context
                            .auxiliary_view_host(WindowOptions::new("positioned side window"))
                            .unwrap(),
                    )
                })
                .clone();
            let view =
                View::with_controller(associated.clone(), Widget::box_(child_size, Color::WHITE));
            let anchored = ViewAnchor::with_view(view, Widget::box_(parent_size, Color::BLACK))
                .with_controller(host)
                .anchor(anchor.get());
            if enable.get() {
                anchored.positioner(policy).into()
            } else {
                anchored.into()
            }
        }
    })
    .unwrap();
    let parent = app.primary_window();
    let _ = app.take_native_window_commands();
    frame(&mut app, parent, parent_size);
    let [child] = app.auxiliary_window_ids(parent).try_into().unwrap();
    let record = app.native_auxiliary_placement(child).unwrap();
    assert_eq!(
        (record.owner, record.anchor, record.positioner),
        (parent, initial, policy)
    );
    assert!(app.native_auxiliary_placement(parent).is_none());
    let _ = app.take_native_window_commands();
    frame(&mut app, child, child_size);

    assert!(anchor.set(moved));
    frame(&mut app, parent, parent_size);
    assert_eq!(app.auxiliary_window_ids(parent), [child]);
    assert_eq!(app.native_auxiliary_placement(child).unwrap().anchor, moved);
    let commands = app.take_native_window_commands();
    assert!(
        !commands
            .iter()
            .any(|command| matches!(command, NativeWindowCommand::Create { .. }))
    );
    assert!(commands.iter().any(|command| matches!(command,
        NativeWindowCommand::Operate(command)
            if command.window_id == child && matches!(command.operation, WindowOperation::RequestRedraw)
    )));

    assert!(enable.set(false));
    frame(&mut app, parent, parent_size);
    assert_eq!(app.auxiliary_window_ids(parent), [child]);
    assert!(app.native_auxiliary_placement(child).is_none());
    assert!(app.close_window(child));
    assert!(app.native_auxiliary_placement(child).is_none());
}

#[test]
fn an_auxiliary_view_remains_outside_its_anchors_inherited_and_paint_branches() {
    use incular_rendering::{DisplayList, PaintCommand};

    #[derive(Clone, Copy)]
    struct ParentOnly;

    const LOCAL: Color = Color::rgba(2, 91, 173, 255);
    const SIDE: Color = Color::rgba(147, 61, 5, 255);
    let side_id = ViewId::new(812_300);
    let display_side = Signal::new(true);
    let local_mounts = Rc::new(RefCell::new(Vec::new()));
    let local_seen = Rc::new(RefCell::new(Vec::new()));
    let side_seen = Rc::new(RefCell::new(Vec::new()));
    let local = Widget::from(Builder::new({
        let local_seen = local_seen.clone();
        move |context| {
            local_seen.borrow_mut().push((
                View::maybe_of(context).unwrap().id,
                context.find::<ParentOnly>().is_some(),
            ));
            Widget::box_(Size::new(160., 100.), LOCAL)
        }
    }))
    .observe_retained_mount({
        let local_mounts = local_mounts.clone();
        move |mounted| local_mounts.borrow_mut().push(mounted)
    });
    let view = View::with_controller(
        ViewController::new(
            side_id,
            ViewMetrics::new(80, 40, 1.),
            RuntimeEnvironment::default(),
        ),
        Builder::new({
            let side_seen = side_seen.clone();
            move |context| {
                side_seen.borrow_mut().push((
                    View::maybe_of(context).unwrap().id,
                    context.find::<ParentOnly>().is_some(),
                ));
                Widget::box_(Size::new(80., 40.), SIDE)
            }
        }),
    );
    let mut app = Application::new({
        let display_side = display_side.clone();
        move |_| {
            let anchor = if display_side.get() {
                ViewAnchor::with_view(view.clone(), local.clone())
            } else {
                ViewAnchor::new(local.clone())
            };
            Widget::environment_scope(ParentOnly, anchor.into())
        }
    })
    .unwrap();
    let parent = app.primary_window();
    let _ = app.take_native_window_commands();
    let paint = |app: &mut Application, view, size| {
        app.run_window_frame_at(view, Constraints::tight(size), Instant::now())
            .unwrap()
            .unwrap()
            .0
    };
    let has_color = |list: &DisplayList, wanted| {
        list.expanded()
            .commands()
            .iter()
            .any(|command| matches!(command, PaintCommand::Rect { color, .. } if *color == wanted))
    };
    let parent_size = Size::new(160., 100.);
    let first = paint(&mut app, parent, parent_size);
    assert!(has_color(&first, LOCAL));
    assert!(!has_color(&first, SIDE));
    assert_eq!(app.auxiliary_window_ids(parent).len(), 1);
    let side_window = app.auxiliary_window_ids(parent)[0];
    let side = paint(&mut app, side_window, Size::new(80., 40.));
    assert!(has_color(&side, SIDE));
    assert!(!has_color(&side, LOCAL));
    assert!(
        local_seen
            .borrow()
            .iter()
            .all(|&(id, is_local)| id != side_id && is_local)
    );
    assert!(!local_seen.borrow().is_empty());
    assert_eq!(side_seen.borrow().as_slice(), [(side_id, false)]);
    assert_eq!(local_mounts.borrow().as_slice(), [true]);
    let _ = app.take_native_window_commands();

    display_side.set(false);
    let restored = paint(&mut app, parent, parent_size);
    assert!(has_color(&restored, LOCAL));
    assert!(!has_color(&restored, SIDE));
    assert_eq!(local_mounts.borrow().as_slice(), [true]);
    let commands = app.take_native_window_commands();
    assert!(app.auxiliary_window_ids(parent).is_empty());
    assert!(commands.iter().any(|command| matches!(
        command,
        NativeWindowCommand::Operate(command)
            if command.window_id == side_window && matches!(command.operation, WindowOperation::Close)
    )));
}
