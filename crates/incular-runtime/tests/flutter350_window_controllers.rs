//! Parents, modality, activation, sizing and delegates of windows, after
//! Flutter's window controllers (`widgets/windowing_test.dart`,
//! `windowing_win32_test.dart` and the Windows runner's
//! `host_window_unittests.cc`).

use std::{cell::RefCell, rc::Rc};

use incular_config::{Constraints, TextDirection};
use incular_core::{InputEvent, Offset, PointerPhase, Rect, Size, time::Instant};
use incular_platform::{
    CapabilitySupport, DisplayId, DisplaySnapshot, LogicalSizeLimits, PhysicalScreenRect,
    PhysicalSize, PlatformCapabilities, PlatformEvent, WindowEvent, WindowId, WindowKind,
    WindowLifecycle, WindowMetrics, WindowObservedState, WindowOperation, WindowOptions,
    WindowPlacement, WindowPositioner,
};
use incular_runtime::{Application, NativeWindowCommand, WindowError};
use incular_widgets::{
    Builder, Directionality, EditableText, HitTestBehavior, SizedBox, TextEditingController,
    Widget, WindowDelegate, WindowOpenError, WindowRegistry, WindowScope,
};

const ANCHOR: Rect = Rect {
    origin: Offset { x: 10., y: 10. },
    size: Size {
        width: 20.,
        height: 20.,
    },
};

fn app() -> Application {
    let mut app =
        Application::new_with_options(WindowOptions::new("Main"), |_| SizedBox::shrink().into())
            .unwrap();
    let _ = app.take_native_window_commands();
    app
}

fn open(app: &mut Application, options: WindowOptions) -> WindowId {
    open_with(app, options, SizedBox::shrink())
}

fn open_with(app: &mut Application, options: WindowOptions, root: impl Into<Widget>) -> WindowId {
    app.open_window(options, root.into()).unwrap().id()
}

fn dialog(parent: WindowId) -> WindowOptions {
    WindowOptions::dialog("Dialog").with_parent(parent)
}

fn popup(parent: WindowId) -> WindowOptions {
    WindowOptions::popup(parent, ANCHOR, WindowPositioner::default())
}

fn tooltip(parent: WindowId) -> WindowOptions {
    WindowOptions::tooltip(parent, ANCHOR, WindowPositioner::default())
}

fn satellite(parent: WindowId) -> WindowOptions {
    WindowOptions::satellite("Tools", parent, WindowPositioner::default())
}

/// The operations queued for the host, without the redraw requests.
fn operations(app: &mut Application) -> Vec<(WindowId, WindowOperation)> {
    app.take_native_window_commands()
        .into_iter()
        .filter_map(|command| match command {
            NativeWindowCommand::Operate(command)
                if command.operation != WindowOperation::RequestRedraw =>
            {
                Some((command.window_id, command.operation))
            }
            _ => None,
        })
        .collect()
}

fn focus(app: &mut Application, from: Option<WindowId>, to: Option<WindowId>) {
    for (window, lifecycle) in [
        (from, WindowLifecycle::Unfocused),
        (to, WindowLifecycle::Focused),
    ] {
        if let Some(window) = window {
            app.handle_window_event(WindowEvent::lifecycle(window, lifecycle));
        }
    }
    let _ = app.take_native_window_commands();
    app.settle_window_focus();
}

fn metrics(app: &mut Application, window: WindowId, width: u32, height: u32) {
    app.handle_window_event(WindowEvent::platform(
        window,
        PlatformEvent::Metrics(WindowMetrics::new(PhysicalSize::new(width, height), 1.)),
    ));
}

fn frame(app: &mut Application, window: WindowId) {
    app.run_window_frame_at(
        window,
        Constraints::tight(Size::new(200., 200.)),
        Instant::now(),
    )
    .unwrap();
}

fn requested_sizes(app: &mut Application, window: WindowId) -> Vec<Size> {
    operations(app)
        .into_iter()
        .filter_map(|(id, operation)| match operation {
            WindowOperation::SetLogicalSize(size) if id == window => Some(size),
            _ => None,
        })
        .collect()
}

#[test]
fn a_dialog_blocks_its_parent_until_it_closes() {
    let mut app = app();
    let main = app.primary_window();
    let dialog = open(&mut app, dialog(main));
    assert_eq!(app.window_parent(dialog), Some(main));
    assert_eq!(
        operations(&mut app),
        [(main, WindowOperation::SetEnabled(false))]
    );
    assert!(app.is_window_blocked(main) && !app.is_window_blocked(dialog));

    focus(&mut app, None, Some(dialog));
    assert!(app.close_window(dialog));
    // The parent takes input again before the dialog goes, so the system
    // has a window of this application to activate.
    assert_eq!(
        operations(&mut app),
        [
            (main, WindowOperation::SetEnabled(true)),
            (dialog, WindowOperation::Close),
            (main, WindowOperation::RequestFocus),
        ]
    );
    assert!(!app.is_window_blocked(main));
}

#[test]
fn a_dialog_without_a_parent_or_on_screen_blocks_nothing() {
    let mut app = app();
    let main = app.primary_window();
    open(&mut app, WindowOptions::dialog("Free"));
    assert!(operations(&mut app).is_empty());

    let mut hidden = dialog(main);
    hidden.visible = false;
    let hidden = app.open_window(hidden, SizedBox::shrink().into()).unwrap();
    assert!(operations(&mut app).is_empty());
    hidden.set_visible(true).unwrap();
    assert!(operations(&mut app).contains(&(main, WindowOperation::SetEnabled(false))));
    hidden.set_visible(false).unwrap();
    assert!(operations(&mut app).contains(&(main, WindowOperation::SetEnabled(true))));
}

#[test]
fn nested_dialogs_leave_only_the_newest_enabled() {
    let mut app = app();
    let main = app.primary_window();
    let tools = open(&mut app, satellite(main));
    let first = open(&mut app, dialog(main));
    let second = open(&mut app, dialog(first));
    let popup = open(&mut app, popup(second));
    let _ = operations(&mut app);
    let blocked = |app: &Application| {
        [main, tools, first, second, popup].map(|window| app.is_window_blocked(window))
    };
    assert_eq!(blocked(&app), [true, true, true, false, false]);
    app.close_window(second);
    let _ = operations(&mut app);
    assert_eq!(blocked(&app), [true, true, false, false, false]);
    app.close_window(first);
    let _ = operations(&mut app);
    assert_eq!(blocked(&app), [false; 5]);
}

#[test]
fn activating_a_blocked_window_activates_its_dialog() {
    let mut app = app();
    let main = app.primary_window();
    let dialog = open(&mut app, dialog(main));
    let _ = operations(&mut app);
    // The task switcher reaches the parent.
    app.handle_window_event(WindowEvent::lifecycle(main, WindowLifecycle::Focused));
    assert_eq!(
        operations(&mut app),
        [(dialog, WindowOperation::RequestFocus)]
    );
    // So does the application itself.
    app.window_handle(main).unwrap().request_focus().unwrap();
    assert_eq!(
        operations(&mut app),
        [(dialog, WindowOperation::RequestFocus)]
    );
}

#[test]
fn a_blocked_window_drops_input() {
    let presses = Rc::new(RefCell::new(0));
    let mut app = Application::new_with_options(WindowOptions::new("Main"), {
        let presses = presses.clone();
        move |_| {
            let presses = presses.clone();
            incular_widgets::GestureDetector::new(SizedBox::expand())
                .behavior(HitTestBehavior::Opaque)
                .on_tap(move || *presses.borrow_mut() += 1)
                .into()
        }
    })
    .unwrap();
    let main = app.primary_window();
    metrics(&mut app, main, 200, 200);
    frame(&mut app, main);
    let tap = |app: &mut Application| {
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            app.handle_window_event(WindowEvent::platform(
                main,
                PlatformEvent::Input(InputEvent::Pointer {
                    phase,
                    position: Offset::new(50., 50.),
                }),
            ));
        }
    };
    tap(&mut app);
    assert_eq!(*presses.borrow(), 1);
    let dialog = open(&mut app, dialog(main));
    let _ = operations(&mut app);
    tap(&mut app);
    assert_eq!(*presses.borrow(), 1);
    app.close_window(dialog);
    tap(&mut app);
    assert_eq!(*presses.borrow(), 2);
}

#[test]
fn a_popup_shares_the_activation_of_the_window_it_belongs_to() {
    let mut app = app();
    let main = app.primary_window();
    let reads = Rc::new(RefCell::new(Vec::new()));
    focus(&mut app, None, Some(main));
    let popup = open_with(&mut app, popup(main), {
        let reads = reads.clone();
        Builder::new(move |context| {
            reads
                .borrow_mut()
                .push(WindowScope::is_activated_of(context));
            SizedBox::shrink().into()
        })
    });
    let _ = app.take_native_window_commands();
    metrics(&mut app, popup, 40, 40);
    frame(&mut app, popup);
    assert_eq!(reads.borrow().last(), Some(&true));
    let _ = operations(&mut app);
    // Activating it activates its owner; a tooltip never activates.
    app.window_handle(popup).unwrap().request_focus().unwrap();
    assert_eq!(
        operations(&mut app),
        [(main, WindowOperation::RequestFocus)]
    );
    let tooltip = open(&mut app, tooltip(main));
    let _ = operations(&mut app);
    app.window_handle(tooltip).unwrap().request_focus().unwrap();
    assert!(operations(&mut app).is_empty());
}

#[test]
fn a_popup_closes_when_another_window_becomes_active() {
    let mut app = app();
    let main = app.primary_window();
    let other = open(&mut app, WindowOptions::new("Other"));
    focus(&mut app, None, Some(main));
    let menu = open(&mut app, popup(main));
    let submenu = open(&mut app, popup(menu));

    // Only its own window, or one that belongs to it, keeps it open.
    focus(&mut app, Some(main), Some(submenu));
    assert!(app.contains_window(menu) && app.contains_window(submenu));
    focus(&mut app, Some(submenu), Some(main));
    assert!(app.contains_window(menu) && app.contains_window(submenu));
    focus(&mut app, Some(main), Some(other));
    assert!(!app.contains_window(menu) && !app.contains_window(submenu));

    // Another application taking the focus counts too.
    focus(&mut app, Some(other), Some(main));
    let menu = open(&mut app, popup(main));
    focus(&mut app, Some(main), None);
    assert!(!app.contains_window(menu));
}

#[test]
fn a_tooltip_closes_when_its_parent_is_resized_or_deactivated() {
    let mut app = app();
    let main = app.primary_window();
    metrics(&mut app, main, 200, 200);
    app.settle_window_focus();
    focus(&mut app, None, Some(main));

    let tip = open(&mut app, tooltip(main));
    metrics(&mut app, main, 200, 200);
    app.settle_window_focus();
    assert!(app.contains_window(tip), "nothing changed");
    metrics(&mut app, main, 220, 200);
    app.settle_window_focus();
    assert!(!app.contains_window(tip));

    let tip = open(&mut app, tooltip(main));
    focus(&mut app, Some(main), None);
    assert!(!app.contains_window(tip));
}

#[test]
fn a_popup_editor_takes_the_keyboard_of_its_window() {
    let mut app = app();
    let main = app.primary_window();
    focus(&mut app, None, Some(main));
    let text = TextEditingController::new();
    let popup = open_with(
        &mut app,
        popup(main),
        Directionality::new(
            TextDirection::Ltr,
            EditableText::new(text.clone()).autofocus(true),
        ),
    );
    metrics(&mut app, popup, 120, 40);
    frame(&mut app, popup);
    frame(&mut app, popup);
    assert_eq!(app.text_input_window(popup), main);
    // Every key press arrives at the window that holds the native focus.
    app.handle_window_event(WindowEvent::platform(
        main,
        PlatformEvent::Input(InputEvent::Text("hi".into())),
    ));
    assert_eq!(text.text(), "hi");
}

#[test]
fn a_shrink_wrapped_window_takes_its_contents_size() {
    let mut app = app();
    let main = app.primary_window();
    let options = WindowOptions::dialog("Sized")
        .with_parent(main)
        .shrink_wrap();
    let content = || SizedBox::from_size(Size::new(180., 90.));

    // A resizable one takes it once; then its user decides.
    let resizable = open_with(&mut app, options.clone(), content());
    metrics(&mut app, resizable, 800, 600);
    frame(&mut app, resizable);
    assert_eq!(requested_sizes(&mut app, resizable), [Size::new(180., 90.)]);
    assert!(app.window_awaits_resize(resizable));
    metrics(&mut app, resizable, 180, 90);
    frame(&mut app, resizable);
    assert!(!app.window_awaits_resize(resizable));
    metrics(&mut app, resizable, 400, 300);
    frame(&mut app, resizable);
    assert!(requested_sizes(&mut app, resizable).is_empty());

    // A fixed one keeps following its content.
    let fixed = WindowOptions {
        resizable: false,
        ..options
    };
    let fixed = open_with(&mut app, fixed, content());
    metrics(&mut app, fixed, 180, 90);
    frame(&mut app, fixed);
    metrics(&mut app, fixed, 400, 300);
    frame(&mut app, fixed);
    assert_eq!(requested_sizes(&mut app, fixed), [Size::new(180., 90.)]);
}

#[test]
fn a_shrink_wrapped_window_fits_the_work_area_and_its_limits() {
    let mut app = app();
    let main = app.primary_window();
    let display = DisplayId::from_parts(0, 0);
    app.publish_displays(
        vec![DisplaySnapshot {
            id: display,
            name: None,
            scale_factor: 1.,
            physical_size: PhysicalSize::new(1000, 700),
            physical_bounds: None,
            logical_bounds: None,
            physical_work_area: Some(PhysicalScreenRect::new(0, 0, 1000, 640)),
            logical_work_area: None,
            is_primary: true,
        }],
        Some(display),
    );
    app.handle_window_event(WindowEvent::state_changed(
        main,
        WindowObservedState {
            current_display: Some(display),
            ..WindowObservedState::default()
        },
    ));
    let mut options = dialog(main).shrink_wrap();
    options.maximum_logical_size = Some(Size::new(500., 5000.));
    let window = open_with(
        &mut app,
        options,
        SizedBox::from_size(Size::new(9000., 9000.)),
    );
    metrics(&mut app, window, 800, 600);
    frame(&mut app, window);
    assert_eq!(requested_sizes(&mut app, window), [Size::new(500., 640.)]);
}

#[test]
fn a_satellite_moves_to_another_parent_but_never_into_its_own_family() {
    let mut app = app();
    let main = app.primary_window();
    let other = open(&mut app, WindowOptions::new("Other"));
    let tools = open(&mut app, satellite(main));
    let child = open(&mut app, satellite(tools));
    let _ = operations(&mut app);
    let handle = app.window_handle(tools).unwrap();

    handle.set_parent(child).unwrap();
    handle.set_parent(tools).unwrap();
    assert!(operations(&mut app).is_empty());
    assert_eq!(app.window_parent(tools), Some(main));

    handle.set_parent(other).unwrap();
    assert_eq!(
        operations(&mut app),
        [(tools, WindowOperation::SetParent(other))]
    );
    assert_eq!(app.window_parent(tools), Some(other));
    app.close_window(main);
    assert!(app.contains_window(tools));
    app.close_window(other);
    assert!(!app.contains_window(tools) && !app.contains_window(child));
}

#[test]
fn operations_a_kind_of_window_does_not_have_are_dropped() {
    let mut app = app();
    let main = app.primary_window();
    let tools = open(&mut app, satellite(main));
    let menu = open(&mut app, popup(main));
    let _ = operations(&mut app);
    let placement = WindowPlacement::beside_parent(WindowPositioner::default());

    let handle = app.window_handle(tools).unwrap();
    handle.set_minimized(true).unwrap();
    handle.set_placement(placement).unwrap();
    app.window_handle(menu).unwrap().set_parent(tools).unwrap();
    assert!(operations(&mut app).is_empty());

    app.window_handle(menu)
        .unwrap()
        .set_placement(placement)
        .unwrap();
    assert_eq!(
        operations(&mut app),
        [(menu, WindowOperation::SetPlacement(placement))]
    );
    assert_eq!(app.window_placement(menu), Some((main, placement)));
}

#[test]
fn a_window_needs_a_living_parent_and_a_host_that_can_place_it() {
    let mut app = app();
    let main = app.primary_window();
    let closed = open(&mut app, WindowOptions::new("Closed"));
    app.close_window(closed);
    assert!(matches!(
        app.open_window(dialog(closed), SizedBox::shrink().into()),
        Err(WindowError::UnknownParent(parent)) if parent == closed
    ));
    app.set_platform_capabilities(PlatformCapabilities::unsupported());
    assert!(matches!(
        app.open_window(popup(main), SizedBox::shrink().into()),
        Err(WindowError::UnsupportedKind(WindowKind::Popup))
    ));
    let mut capable = PlatformCapabilities::unsupported();
    capable.display.set_window_position = CapabilitySupport::Supported;
    app.set_platform_capabilities(capable);
    open(&mut app, popup(main));
}

#[test]
fn a_delegate_decides_about_closing_and_hears_when_it_is_done() {
    let mut app = app();
    let main = app.primary_window();
    let window = open(&mut app, dialog(main));
    let log = Rc::new(RefCell::new(Vec::new()));
    let (asked, gone) = (log.clone(), log.clone());
    let mut allow = false;
    assert!(
        app.set_window_delegate(
            window,
            WindowDelegate::new()
                .on_close_requested(move || {
                    asked.borrow_mut().push("asked");
                    std::mem::replace(&mut allow, true)
                })
                .on_destroyed(move || gone.borrow_mut().push("gone")),
        )
    );
    let close = |app: &mut Application| {
        app.handle_window_event(WindowEvent::platform(window, PlatformEvent::CloseRequested));
    };
    close(&mut app);
    assert!(app.contains_window(window));
    assert_eq!(*log.borrow(), ["asked"]);
    close(&mut app);
    assert!(!app.contains_window(window));
    assert_eq!(*log.borrow(), ["asked", "asked", "gone"]);
    assert!(!app.set_window_delegate(window, WindowDelegate::new()));
}

#[test]
fn any_widget_can_open_and_control_a_window() {
    let slot = Rc::new(RefCell::new(None));
    let mut app = Application::new_with_options(WindowOptions::new("Main"), {
        let slot = slot.clone();
        move |_| {
            let slot = slot.clone();
            Builder::new(move |context| {
                *slot.borrow_mut() =
                    Some((WindowRegistry::of(context), WindowScope::of(context).id));
                SizedBox::shrink().into()
            })
            .into()
        }
    })
    .unwrap();
    let main = app.primary_window();
    metrics(&mut app, main, 200, 200);
    frame(&mut app, main);
    let _ = app.take_native_window_commands();
    let (windows, this) = slot.borrow().clone().expect("the widget built");
    assert_eq!(this, main);

    let gone = Rc::new(RefCell::new(false));
    let dialog = windows
        .open(
            dialog(this),
            SizedBox::shrink(),
            WindowDelegate::new().on_destroyed({
                let gone = gone.clone();
                move || *gone.borrow_mut() = true
            }),
        )
        .unwrap();
    assert_eq!(windows.windows().len(), 2);
    assert_eq!(dialog.parent().map(|parent| parent.id()), Some(main));
    assert_eq!(dialog.data().unwrap().kind, WindowKind::Dialog);
    assert_eq!(dialog.offset_from_parent(), None);

    dialog.set_title("Renamed");
    dialog.set_size_limits(LogicalSizeLimits::default());
    let _ = operations(&mut app);
    assert_eq!(&*dialog.data().unwrap().title, "Renamed");
    app.handle_window_event(WindowEvent::state_changed(
        dialog.id(),
        WindowObservedState {
            offset_from_parent: Some(Offset::new(12., 34.)),
            ..WindowObservedState::default()
        },
    ));
    assert_eq!(dialog.offset_from_parent(), Some(Offset::new(12., 34.)));

    dialog.close();
    let _ = operations(&mut app);
    assert!(*gone.borrow() && !dialog.is_open());
    assert_eq!(
        windows
            .open(
                WindowOptions::dialog("Late").with_parent(dialog.id()),
                SizedBox::shrink(),
                WindowDelegate::new(),
            )
            .unwrap_err(),
        WindowOpenError::UnknownParent(dialog.id())
    );
}

#[test]
fn the_default_registry_exists_without_windowing_and_opens_nothing() {
    // `windowing_test.dart:341`, `:346` and `:354`.
    let windows = WindowRegistry::default();
    for (options, kind) in [
        (WindowOptions::new("Window"), WindowKind::Regular),
        (WindowOptions::dialog("Dialog"), WindowKind::Dialog),
    ] {
        let opened = windows.open(options, SizedBox::shrink(), WindowDelegate::new());
        assert_eq!(opened, Err(WindowOpenError::Unsupported(kind)));
    }
    assert!(windows.windows().is_empty());
}
