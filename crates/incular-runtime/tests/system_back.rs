//! What Android's Back reaches, and which apps the system asks about it.
//! Android 13 and later send Back to an app only while
//! `Runtime::framework_handles_back` is true.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::Constraints;
use incular_core::{Size, time::Instant};
use incular_runtime::Runtime;
use incular_widgets::{
    BackButtonListener, BasicRouterDelegate, Center, OverlayPortal, PopScope, RawTooltip,
    RawTooltipController, RootBackButtonDispatcher, RouteInformation, Router, RouterConfig,
    SizedBox, TooltipComponentBuilder, TransientDismissPolicy, TransientDismissReason, Widget,
    WidgetsApp,
};

fn mount(widget: impl Into<Widget>) -> Runtime {
    let mut runtime = Runtime::new(WidgetsApp::new(widget).into()).unwrap();
    draw(&mut runtime);
    runtime
}

fn draw(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(320., 240.)))
        .unwrap();
}

#[test]
fn a_popup_closed_by_back_is_told_so() {
    let reasons = Rc::new(RefCell::new(Vec::new()));
    let popup = OverlayPortal::new(SizedBox::square(40.))
        .show(true)
        // The test's window never gets the focus.
        .dismiss_policy(TransientDismissPolicy {
            focus_loss: false,
            ..TransientDismissPolicy::interactive()
        })
        .overlay_child(SizedBox::square(20.))
        .on_dismiss({
            let reasons = reasons.clone();
            move |reason| reasons.borrow_mut().push(reason)
        });
    let mut runtime = mount(popup);
    assert!(runtime.framework_handles_back());
    assert!(runtime.handle_back_button());
    assert_eq!(*reasons.borrow(), [TransientDismissReason::Back]);
}

#[test]
fn an_open_tooltip_does_not_take_back() {
    let controller = RawTooltipController::new();
    let tooltip = RawTooltip::with_builder(
        SizedBox::square(100.),
        TooltipComponentBuilder::new(|| SizedBox::square(20.).into()),
    )
    .controller(controller.clone());
    let mut runtime = mount(Center::new(tooltip));
    controller.show_at(Instant::now());
    draw(&mut runtime);
    assert_eq!(runtime.tree().transient_surfaces().len(), 1);
    assert!(!runtime.framework_handles_back());
    assert!(!runtime.handle_back_button());
}

#[test]
fn the_system_asks_an_app_that_only_listens_for_back() {
    let handles = Rc::new(Cell::new(true));
    let calls = Rc::new(Cell::new(0));
    let listener = BackButtonListener::new(SizedBox::expand()).on_back_button_pressed({
        let (handles, calls) = (handles.clone(), calls.clone());
        move || {
            calls.set(calls.get() + 1);
            handles.get()
        }
    });
    let mut runtime = mount(listener);
    assert!(runtime.framework_handles_back());
    assert!(runtime.handle_back_button());
    // It may decline, and the host then leaves the app.
    handles.set(false);
    assert!(!runtime.handle_back_button());
    assert_eq!(calls.get(), 2);
}

#[test]
fn a_root_callback_asks_for_back_and_a_router_alone_does_not() {
    let root = RootBackButtonDispatcher::new();
    let delegate = BasicRouterDelegate::<RouteInformation>::new(|| SizedBox::expand().into());
    delegate.on_pop_route(|| false);
    let router =
        Router::from_config(RouterConfig::new(delegate).with_back_button_dispatcher(root.clone()));
    let mut runtime = mount(router);
    assert!(!runtime.framework_handles_back(), "nothing to pop");

    let subscription = root.add_callback(|| true);
    assert!(runtime.framework_handles_back());
    assert!(runtime.handle_back_button());
    drop(subscription);
    assert!(!runtime.framework_handles_back());
    assert!(!runtime.handle_back_button());
}

#[test]
fn a_listener_inside_a_router_asks_for_back_while_mounted() {
    let shown = Rc::new(Cell::new(true));
    let delegate = BasicRouterDelegate::<RouteInformation>::new({
        let shown = shown.clone();
        move || {
            if shown.get() {
                BackButtonListener::new(SizedBox::expand())
                    .on_back_button_pressed(|| true)
                    .into()
            } else {
                SizedBox::expand().into()
            }
        }
    });
    let router = Router::from_config(
        RouterConfig::new(delegate.clone())
            .with_back_button_dispatcher(RootBackButtonDispatcher::new()),
    );
    let mut runtime = mount(router);
    assert!(runtime.framework_handles_back());
    assert!(runtime.handle_back_button());
    shown.set(false);
    delegate.notify();
    draw(&mut runtime);
    assert!(!runtime.framework_handles_back());
}

/// `Application::new(|_| content)` mounts no `WidgetsApp`, so no route either.
fn mount_without_routes(widget: impl Into<Widget>) -> Runtime {
    let mut runtime = Runtime::new(widget.into()).unwrap();
    draw(&mut runtime);
    runtime
}

#[test]
fn a_pop_scope_guards_an_app_without_routes() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let scope = PopScope::new(SizedBox::expand())
        .can_pop(false)
        .on_pop_invoked({
            let calls = calls.clone();
            move |popped| calls.borrow_mut().push(popped)
        });
    let controller = scope.controller();
    let mut runtime = mount_without_routes(scope);
    assert!(runtime.framework_handles_back());
    assert!(runtime.handle_back_button());
    assert_eq!(*calls.borrow(), [false]);

    controller.set_can_pop(true);
    draw(&mut runtime);
    assert!(!runtime.framework_handles_back());
    assert!(!runtime.handle_back_button(), "Android leaves the app");
}

#[test]
fn scopes_inside_each_other_guard_an_app_without_routes_together() {
    let inner = PopScope::new(SizedBox::expand()).can_pop(false);
    let inside = inner.controller();
    let calls = Rc::new(Cell::new(0));
    let listener = BackButtonListener::new(inner).on_back_button_pressed({
        let calls = calls.clone();
        move || {
            calls.set(calls.get() + 1);
            false
        }
    });
    let mut runtime = mount_without_routes(PopScope::new(listener));
    assert!(runtime.framework_handles_back());
    assert!(runtime.handle_back_button());
    assert_eq!(calls.get(), 1);
    inside.set_can_pop(true);
    draw(&mut runtime);
    assert!(!runtime.handle_back_button());
    assert_eq!(calls.get(), 2);
}
