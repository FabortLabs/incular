use incular_config::Constraints;
use incular_core::Size;
use incular_runtime::Runtime;
use incular_widgets::{RouteInformation, Text, WidgetsApp, WidgetsAppController};

fn draw(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(320., 240.)))
        .unwrap();
}

fn case(inner_first: bool) {
    let (outer, inner) = if inner_first {
        let inner = WidgetsAppController::new();
        (WidgetsApp::new(Text::new("outer base")), inner)
    } else {
        (
            WidgetsApp::new(Text::new("outer base")),
            WidgetsAppController::new(),
        )
    };
    let root = outer.controller();
    inner.set_home_widget(Text::new("inner home").into());
    inner.register_route("/detail", || Text::new("inner detail").into());
    inner.push_route("/detail").unwrap();
    root.register_route("/nested", {
        let inner = inner.clone();
        move || inner.clone().into_widget()
    });
    root.register_route("/cover", || Text::new("outer cover").into());
    root.push_route("/nested").unwrap();

    let mut runtime = Runtime::new(outer.into()).unwrap();
    draw(&mut runtime);
    let path = |controller: &WidgetsAppController| controller.current_route();
    let names = [&root, &inner];

    root.push_route("/cover").unwrap();
    draw(&mut runtime);
    assert!(runtime.handle_back_button());
    assert_eq!(
        names.map(path),
        [
            RouteInformation::new("/nested"),
            RouteInformation::new("/detail")
        ]
    );
    draw(&mut runtime);

    assert!(runtime.handle_back_button());
    assert_eq!(
        names.map(path),
        [RouteInformation::new("/nested"), RouteInformation::new("/")]
    );
    draw(&mut runtime);

    assert!(runtime.handle_back_button());
    assert_eq!(path(&root), RouteInformation::new("/"));
    draw(&mut runtime);
    assert!(!runtime.handle_back_button());
}

#[test]
fn ordinary_back_ignores_a_hidden_named_controller() {
    case(false);
}

#[test]
fn ordinary_back_goes_to_the_visible_nested_named_controller_first() {
    case(true);
}

#[test]
fn a_named_inner_root_can_defer_back_before_bubbling_to_its_parent() {
    use incular_widgets::WillPopScope;
    use std::{
        cell::RefCell,
        future::poll_fn,
        rc::Rc,
        task::{Poll, Waker},
    };
    let gate = Rc::new(RefCell::new((None::<bool>, None::<Waker>)));
    let inner = WidgetsAppController::new();
    inner.set_home_widget(
        WillPopScope::new(
            {
                let gate = gate.clone();
                move || {
                    let gate = gate.clone();
                    poll_fn(move |cx| {
                        let mut gate = gate.borrow_mut();
                        if let Some(value) = gate.0.take() {
                            Poll::Ready(value)
                        } else {
                            gate.1 = Some(cx.waker().clone());
                            Poll::Pending
                        }
                    })
                }
            },
            Text::new("inner root"),
        )
        .into(),
    );
    let app = WidgetsApp::new(Text::new("outer root"));
    let outer = app.controller();
    outer.register_route("/nested", move || inner.clone().into_widget());
    outer.push_route("/nested").unwrap();
    let mut runtime = Runtime::new(app.into()).unwrap();
    draw(&mut runtime);

    for allow in [false, true] {
        assert!(runtime.handle_back_button());
        assert_eq!(outer.current_route().location(), "/nested");
        assert!(!runtime.take_deferred_host_back());
        let waker = {
            let mut gate = gate.borrow_mut();
            gate.0 = Some(allow);
            gate.1
                .take()
                .expect("named route started the legacy callback")
        };
        waker.wake();
        draw(&mut runtime);
        assert!(
            !runtime.take_deferred_host_back(),
            "the outer navigator owns the fallback"
        );
        assert_eq!(
            outer.current_route().location(),
            if allow { "/" } else { "/nested" }
        );
    }
}

#[test]
fn an_unmounted_named_controller_can_still_be_used_directly_but_does_not_own_view_back() {
    let unrelated = WidgetsAppController::new();
    unrelated.set_home_widget(Text::new("base").into());
    unrelated.register_route("/detail", || Text::new("detail").into());
    unrelated.push_route("/detail").unwrap();

    let mut runtime = Runtime::new(WidgetsApp::new(Text::new("another view")).into()).unwrap();
    draw(&mut runtime);
    assert!(!runtime.handle_back_button());
    assert_eq!(unrelated.current_route().location(), "/detail");
    assert!(
        unrelated.dispatch_back(),
        "explicit calls can still use this independent controller"
    );
    assert_eq!(unrelated.current_route().location(), "/");
}

#[test]
fn a_current_named_child_owns_back_without_animating_its_animated_parent() {
    use incular_core::Offset;
    use incular_navigation::{Navigator, PageRouteBuilder, Route};
    use incular_runtime::RouteOutlet;
    use incular_widgets::{
        BackGestureEvent, Directionality, PredictiveBackEvent, SizedBox, Stack, SwipeEdge,
        TextDirection, Widget,
    };
    use std::{cell::RefCell, rc::Rc};

    let inner = WidgetsAppController::new();
    inner.set_home_widget(SizedBox::expand().into());
    inner.register_route("/detail", || SizedBox::expand().into());
    inner.push_route("/detail").unwrap();

    let outer = Navigator::new();
    outer.push(Route::new("outer base", SizedBox::expand()));
    let holder =
        outer.push(PageRouteBuilder::new("outer holder", inner.clone().into_widget()).build());
    let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
    let outlet = Rc::new(RefCell::new(RouteOutlet::new(
        &outer,
        &runtime.spawner().scope(),
    )));
    let root = runtime.tree().root().unwrap();
    runtime
        .register_builder(root, {
            let outlet = outlet.clone();
            move || {
                Stack::new([Directionality::new(
                    TextDirection::Ltr,
                    outlet.borrow().widget(),
                )])
                .into()
            }
        })
        .unwrap();
    let constraints = Constraints::tight(Size::new(320., 240.));
    runtime.run_frame(constraints).unwrap();
    RouteOutlet::attach(&outlet, &mut runtime).unwrap();
    RouteOutlet::present_frame(&outlet, &mut runtime, constraints).unwrap();
    let swipe = BackGestureEvent::Start(PredictiveBackEvent::new(
        Some(Offset::new(12., 100.)),
        0.,
        SwipeEdge::Left,
    ));

    assert!(
        !runtime.handle_back_gesture(swipe),
        "the named child has no swipe animation"
    );
    assert!(!outer.user_gesture_in_progress());
    assert!(runtime.handle_back_button());
    assert_eq!(inner.current_route().location(), "/");
    assert_eq!(outer.current().unwrap().id, holder);
    RouteOutlet::present_frame(&outlet, &mut runtime, constraints).unwrap();

    assert!(
        runtime.handle_back_gesture(swipe),
        "Back now bubbles to the animated parent"
    );
    assert!(outer.user_gesture_in_progress());
    assert!(runtime.handle_back_gesture(BackGestureEvent::Cancel));
}
