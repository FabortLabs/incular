use std::{cell::RefCell, rc::Rc};

use incular_config::Constraints;
use incular_core::Size;
use incular_navigation::{Navigator, Route};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{PopScope, SizedBox, Stack, Widget};

const VIEW: Size = Size {
    width: 320.,
    height: 240.,
};

fn scene(
    navigator: &Navigator,
    inner: Option<&Navigator>,
) -> (
    Runtime,
    Rc<RefCell<RouteOutlet>>,
    Option<Rc<RefCell<RouteOutlet>>>,
) {
    let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
    let scope = runtime.spawner().scope();
    let outlet = Rc::new(RefCell::new(RouteOutlet::new(navigator, &scope)));
    let nested = inner.map(|navigator| Rc::new(RefCell::new(RouteOutlet::new(navigator, &scope))));
    runtime
        .register_builder(runtime.tree().root().unwrap(), {
            let outlet = outlet.clone();
            move || Stack::new([outlet.borrow().widget()]).into()
        })
        .unwrap();
    (runtime, outlet, nested)
}

fn begin(
    runtime: &mut Runtime,
    outlet: &Rc<RefCell<RouteOutlet>>,
    nested: Option<&Rc<RefCell<RouteOutlet>>>,
) {
    runtime.run_frame(Constraints::tight(VIEW)).unwrap();
    RouteOutlet::attach(outlet, runtime).unwrap();
    if let Some(nested) = nested {
        RouteOutlet::attach_nested(outlet, nested).unwrap();
    }
    draw(runtime, outlet);
}

fn draw(runtime: &mut Runtime, outlet: &Rc<RefCell<RouteOutlet>>) {
    RouteOutlet::present_frame(outlet, runtime, Constraints::tight(VIEW)).unwrap();
}

#[test]
fn a_root_pop_scope_veto_claims_system_back_without_popping_the_route() {
    let outer = Navigator::new();
    let nested = Navigator::new();
    nested.push(Route::new(
        "/inner",
        Widget::from(SizedBox::expand()).with_key("inner page"),
    ));
    let (mut runtime, outlet, inner_outlet) = scene(&outer, Some(&nested));
    let calls = Rc::new(RefCell::new(Vec::new()));
    let scope = PopScope::new(RouteOutlet::nested_widget(inner_outlet.as_ref().unwrap()))
        .can_pop(false)
        .on_pop_invoked({
            let calls = calls.clone();
            move |popped| calls.borrow_mut().push(popped)
        });
    let controller = scope.controller();
    let home = outer.push(Route::new("/", scope));
    begin(&mut runtime, &outlet, inner_outlet.as_ref());
    assert!(
        runtime
            .tree()
            .element_with_key(&"inner page".into())
            .is_some()
    );

    assert!(
        runtime.handle_back_button(),
        "a vetoed root still consumes native Back"
    );
    assert_eq!(outer.current().unwrap().id, home);
    assert_eq!(nested.current().unwrap().name, "/inner");
    assert_eq!(*calls.borrow(), [false]);

    controller.set_can_pop(true);
    assert!(
        !runtime.handle_back_button(),
        "neither mounted stack can pop"
    );
    assert_eq!(outer.current().unwrap().id, home);
}

#[test]
fn a_mounted_route_pop_scope_reports_denial_and_then_a_successful_pop() {
    let navigator = Navigator::new();
    let initial = navigator.push(Route::new("/", SizedBox::expand()));
    let (mut runtime, outlet, _) = scene(&navigator, None);
    begin(&mut runtime, &outlet, None);

    let calls = Rc::new(RefCell::new(Vec::new()));
    let scope = PopScope::new(SizedBox::expand())
        .can_pop(false)
        .on_pop_invoked({
            let calls = calls.clone();
            move |popped| calls.borrow_mut().push(popped)
        });
    let controller = scope.controller();
    let detail = navigator.push(Route::new("/detail", scope));
    draw(&mut runtime, &outlet);
    assert!(runtime.handle_back_button());
    assert_eq!(navigator.current().unwrap().id, detail);
    assert_eq!(*calls.borrow(), [false]);

    controller.set_can_pop(true);
    assert!(runtime.handle_back_button());
    assert_eq!(navigator.current().unwrap().id, initial);
    assert_eq!(*calls.borrow(), [false, true]);
    draw(&mut runtime, &outlet);
}

#[test]
fn the_named_app_uses_only_the_current_named_routes_pop_scope() {
    use incular_widgets::WidgetsApp;

    let calls = Rc::new(RefCell::new(Vec::new()));
    let root = PopScope::new(SizedBox::expand())
        .can_pop(false)
        .on_pop_invoked({
            let calls = calls.clone();
            move |did_pop| calls.borrow_mut().push(did_pop)
        });
    let veto = root.controller();
    let app = WidgetsApp::new(root).route("/detail", || SizedBox::expand().into());
    let controller = app.controller();
    let mut runtime = Runtime::new(app.into()).unwrap();
    let constraints = Constraints::tight(VIEW);
    runtime.run_frame(constraints).unwrap();
    controller.push_route("/detail").unwrap();
    runtime.run_frame(constraints).unwrap();

    assert!(runtime.handle_back_button());
    assert_eq!(controller.current_route().location(), "/");
    assert!(
        calls.borrow().is_empty(),
        "the covered root cannot veto the detail"
    );
    runtime.run_frame(constraints).unwrap();

    assert!(runtime.handle_back_button());
    assert_eq!(*calls.borrow(), [false], "the revealed root claims Back");
    veto.set_can_pop(true);
    assert!(!runtime.handle_back_button());
    assert_eq!(controller.current_route().location(), "/");
}

#[test]
fn a_mounted_pop_veto_prevents_a_visual_swipe_until_it_is_removed() {
    use incular_core::{Offset, time::Instant};
    use incular_navigation::PageRouteBuilder;
    use incular_widgets::{BackGestureEvent, PredictiveBackEvent, SwipeEdge};
    use std::time::Duration;

    let nav = Navigator::new();
    let home = nav.push(Route::new("/", SizedBox::expand()));
    let (mut runtime, outlet, _) = scene(&nav, None);
    begin(&mut runtime, &outlet, None);

    let scope = PopScope::new(SizedBox::expand()).can_pop(false);
    let veto = scope.controller();
    let detail = PageRouteBuilder::new("/detail", scope).build();
    let animation = detail.transition.animation().unwrap();
    let detail_id = nav.push(detail);
    let constraints = Constraints::tight(VIEW);
    let now = Instant::now();
    for elapsed in [0, 350] {
        RouteOutlet::present_frame_at(
            &outlet,
            &mut runtime,
            constraints,
            now + Duration::from_millis(elapsed),
        )
        .unwrap();
    }
    assert!(animation.is_completed());
    let start = BackGestureEvent::Start(PredictiveBackEvent::new(
        Some(Offset::new(12., 100.)),
        0.20,
        SwipeEdge::Left,
    ));
    assert!(!runtime.handle_back_gesture(start));
    assert!(animation.is_completed());
    assert!(!nav.user_gesture_in_progress());
    assert!(
        runtime.handle_back_button(),
        "ordinary Back is handled by the veto"
    );
    assert_eq!(nav.current().unwrap().id, detail_id);

    veto.set_can_pop(true);
    assert!(runtime.handle_back_gesture(start));
    assert!((animation.value() - 0.80).abs() < 1e-5);
    assert!(runtime.handle_back_gesture(BackGestureEvent::Commit));
    assert_eq!(nav.current().unwrap().id, home);
}

fn modal_disposition(runtime: &Runtime, key: &str) -> incular_navigation::RoutePopDisposition {
    let tree = runtime.tree();
    let id = tree.element_with_key(&key.into()).unwrap();
    tree.with_element_context(id, |context| {
        incular_navigation::ModalRoute::of(context)
            .expect("mounted neutral page")
            .pop_disposition()
    })
    .unwrap()
}

/// pop_scope_test.dart:40 (route disposition; Android host bit is separate).
#[test]
fn toggling_a_mounted_root_scope_switches_between_do_not_pop_and_bubble() {
    use incular_navigation::RoutePopDisposition::{Bubble, DoNotPop, Pop};

    let nav = Navigator::new();
    let scope =
        PopScope::new(Widget::from(SizedBox::expand()).with_key("root probe")).can_pop(false);
    let veto = scope.controller();
    let home = nav.push(Route::new("/", scope));
    let (mut runtime, outlet, _) = scene(&nav, None);
    begin(&mut runtime, &outlet, None);
    assert_eq!(modal_disposition(&runtime, "root probe"), DoNotPop);

    veto.set_can_pop(true);
    draw(&mut runtime, &outlet);
    assert_eq!(modal_disposition(&runtime, "root probe"), Bubble);
    assert_eq!(nav.current().unwrap().id, home);

    nav.push(Route::new(
        "/eligible",
        Widget::from(SizedBox::expand()).with_key("eligible"),
    ));
    draw(&mut runtime, &outlet);
    assert_eq!(modal_disposition(&runtime, "eligible"), Pop);
    assert_eq!(modal_disposition(&runtime, "root probe"), Bubble);
}

/// pop_scope_test.dart:321 (route disposition; Android host bit is separate).
#[test]
fn removing_the_veto_widget_restores_the_same_roots_bubbling_disposition() {
    use incular_navigation::RoutePopDisposition::{Bubble, DoNotPop};
    use std::cell::Cell;

    let nav = Navigator::new();
    let revision = Rc::new(Cell::new(0));
    let home = nav.push(Route::new(
        "/",
        Widget::stateful_builder(revision.clone(), {
            let revision = revision.clone();
            move |_| {
                let probe = Widget::from(SizedBox::expand()).with_key("root probe");
                if revision.get() == 0 {
                    PopScope::new(probe).can_pop(false).into()
                } else {
                    probe
                }
            }
        }),
    ));
    let (mut runtime, outlet, _) = scene(&nav, None);
    begin(&mut runtime, &outlet, None);
    assert_eq!(modal_disposition(&runtime, "root probe"), DoNotPop);

    revision.set(1);
    draw(&mut runtime, &outlet);
    assert_eq!(modal_disposition(&runtime, "root probe"), Bubble);
    assert_eq!(nav.current().unwrap().id, home);
    assert!(!runtime.handle_back_button());
}
