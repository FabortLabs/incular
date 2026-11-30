//! Exercises ViewAnchor through the actual application/native command boundary.
use std::{cell::RefCell, rc::Rc};

use incular_config::{Constraints, RuntimeEnvironment};
use incular_core::{Color, Size, time::Instant};
use incular_platform::{
    PhysicalSize, PlatformEvent, WindowEvent, WindowFocusDirection, WindowFocusEvent, WindowId,
    WindowMetrics, WindowOperation, WindowOptions,
};
use incular_runtime::{Application, NativeWindowCommand, Signal};
use incular_widgets::{
    Builder, Column, Focus, FocusNode, View, ViewAnchor, ViewAnchorController, ViewController,
    ViewId, ViewLifecycle, ViewMetrics, Widget,
};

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
        let child_host_seen = child_host_seen.clone();
        let side_child: Widget = Focus::new(Builder::new(move |context| {
            child_host_seen.borrow_mut().push(View::of(context).id);
            Widget::box_(Size::new(20., 20.), Color::WHITE)
        }))
        .node(child_focus)
        .into();
        move |context| {
            let local = Widget::box_(parent_size, Color::BLACK);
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
    let activations: Vec<_> = commands
        .iter()
        .filter_map(|command| match command {
            NativeWindowCommand::Operate(command)
                if matches!(command.operation, WindowOperation::RequestFocus) =>
            {
                Some(command.window_id)
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        activations,
        [child],
        "no activation for the surrounding view"
    );
    assert!(!view.data().focused, "a request is not an acknowledgment");

    app.handle_window_event(WindowEvent::focus(WindowFocusEvent {
        window_id: child,
        focused: true,
        direction: WindowFocusDirection::Forward,
    }));
    assert!(view.data().focused);
    assert_eq!(view.data().lifecycle, ViewLifecycle::Focused);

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
    assert_eq!(anchor.borrow().as_ref().unwrap().active_handle(), None);
    assert!(!child_focus.has_primary_focus());
    assert_eq!(view.data().lifecycle, ViewLifecycle::Hidden);
}
