use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::{Constraints, TextDirection};
use incular_core::{InputEvent, Offset, PointerPhase, Size, time::Instant};
use incular_navigation::{Navigator, PageRouteBuilder, Route};
use incular_runtime::{RouteOutlet, Runtime};
use incular_semantics::SemanticAnnotationFlag as Flag;
use incular_widgets::{
    Column, Directionality, Expanded, GestureDetector, HitTestBehavior, Semantics, SizedBox, Stack,
    Text, Widget, WidgetsApp, internal::Key,
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

fn label(name: &'static str) -> Widget {
    Widget::from(Text::new(name)).with_key(name)
}

fn page(name: &'static str) -> Route {
    PageRouteBuilder::new(name, label(name)).build()
}

fn control(child: impl Into<Widget>, act: impl Fn() + 'static) -> Widget {
    GestureDetector::new(SizedBox::expand().child(child))
        .behavior(HitTestBehavior::Opaque)
        .on_tap(act)
        .into()
}

fn tap(rt: &mut Runtime) {
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let _ = rt.handle_input(InputEvent::Pointer {
            phase,
            position: Offset::new(400., 300.),
        });
    }
}

fn visible(rt: &Runtime, text: &str) -> bool {
    rt.tree()
        .semantics()
        .iter()
        .any(|(_, node)| node.label.as_deref() == Some(text))
}

struct Host {
    rt: Runtime,
    outlet: Rc<RefCell<RouteOutlet>>,
    clock: Instant,
}

impl Host {
    fn mount(nav: &Navigator) -> Self {
        let mut rt = Runtime::new(
            Directionality::new(TextDirection::Ltr, Stack::new(Vec::<Widget>::new())).into(),
        )
        .unwrap();
        let outlet = Rc::new(RefCell::new(RouteOutlet::new(nav, &rt.spawner().scope())));
        rt.register_builder(rt.tree().root().unwrap(), {
            let outlet = outlet.clone();
            move || Directionality::new(TextDirection::Ltr, outlet.borrow().widget()).into()
        })
        .unwrap();
        let clock = Instant::now();
        rt.run_frame_at(Constraints::tight(VIEW), clock).unwrap();
        RouteOutlet::attach(&outlet, &mut rt).unwrap();
        let mut host = Self { rt, outlet, clock };
        host.frame(0);
        host
    }

    fn frame(&mut self, millis: u64) {
        RouteOutlet::present_frame_at(
            &self.outlet,
            &mut self.rt,
            Constraints::tight(VIEW),
            self.clock + Duration::from_millis(millis),
        )
        .unwrap();
        self.rt.tree().verify_invariants().unwrap();
    }

    fn settle(&mut self, millis: u64) {
        self.frame(millis);
        self.frame(millis);
        self.frame(millis + 500);
        self.frame(millis + 516);
    }

    fn mounted(&self, name: &str) -> bool {
        self.rt.tree().element_with_key(&Key::from(name)).is_some()
    }
}

#[test]
fn a_live_page_can_pop_the_entire_route_stack_without_an_exception() {
    let nav = Navigator::new();
    nav.push(page("/"));
    nav.push(page("A"));
    let button = control(label("B"), {
        let nav = nav.clone();
        move || {
            let _ = nav.pop_until(|_| false);
        }
    });
    nav.push(PageRouteBuilder::new("/A/B", button).build());
    let mut host = Host::mount(&nav);
    assert!(visible(&host.rt, "B"));
    tap(&mut host.rt);
    host.settle(1);
    assert!(nav.routes().is_empty());
    assert!(["/", "A", "B"].into_iter().all(|name| !host.mounted(name)));
}

#[test]
fn a_bulk_push_keeps_the_matched_route_and_every_route_below_it() {
    let nav = Navigator::new();
    let root = nav.push(page("home"));
    let a = nav.push(PageRouteBuilder::new("/A", label("page A")).build());
    let button = control(label("B"), {
        let nav = nav.clone();
        move || {
            nav.push_and_remove_until(page("page D"), |candidate| candidate.name == "/A");
        }
    });
    nav.push(PageRouteBuilder::new("/A/B", button).build());
    let mut host = Host::mount(&nav);
    assert!(visible(&host.rt, "B"));
    tap(&mut host.rt);
    host.settle(1);
    assert!(visible(&host.rt, "page D"));
    assert_eq!(nav.routes()[0].id, root);
    assert_eq!(nav.routes()[1].id, a);
    assert_eq!(nav.pop().unwrap().name, "page D");
    host.settle(550);
    assert!(visible(&host.rt, "page A"));
    assert_eq!(nav.pop().unwrap().id, a);
    host.settle(1100);
    assert!(visible(&host.rt, "home"));
    assert_eq!(nav.current().unwrap().id, root);
}

#[test]
fn a_bulk_push_retains_every_retiring_page_until_the_new_push_finishes() {
    let nav = Navigator::new();
    let first = nav.push(page("root"));
    let mut host = Host::mount(&nav);
    assert!(visible(&host.rt, "root"));
    let mut results = Vec::new();
    let mut subscriptions = Vec::new();
    let completed = Rc::new(RefCell::new(Vec::new()));
    for (index, name) in ["1", "2", "3"].into_iter().enumerate() {
        let result = nav.push_with_result::<()>(page(name));
        let completed = completed.clone();
        subscriptions.push(nav.lifetime_of(result.id()).unwrap().on_ended(move || {
            completed.borrow_mut().push(name);
        }));
        results.push(result);
        host.settle(1 + (index as u64) * 550);
        assert!(visible(&host.rt, name));
    }
    assert!(
        ["root", "1", "2", "3"]
            .into_iter()
            .all(|name| host.mounted(name))
    );
    nav.push_and_remove_until(page("4"), |route| route.id == first);
    let entry = nav.current().unwrap().transition.animation().unwrap();
    assert!(results.iter().all(|result| result.is_complete()));
    assert_eq!(*completed.borrow(), ["3", "2", "1"]);
    host.frame(1651);
    host.frame(1651);
    for (millis, progress) in [(1651, 0.), (1771, 0.4), (1891, 0.8)] {
        host.frame(millis);
        // The incoming route's ModalBarrier blocks the semantics of routes
        // painted below it, as Flutter's BlockSemantics does; they stay mounted.
        assert!(host.mounted("3") && visible(&host.rt, "4"));
        assert!((entry.value() - progress).abs() < 0.0001, "at {millis} ms");
    }
    assert!(
        ["1", "2", "root"]
            .into_iter()
            .all(|name| host.mounted(name))
    );
    host.frame(2011);
    assert_eq!(entry.value(), 1.);
    assert!(visible(&host.rt, "4") && host.mounted("root"));
    assert!(["1", "2", "3"].into_iter().all(|name| !host.mounted(name)));
    assert_eq!(nav.pop().unwrap().name, "4");
    host.settle(2012);
    assert!(visible(&host.rt, "root"));
    assert!(!host.mounted("4"));
}

#[test]
fn named_page_navigation_exports_each_live_route_scope_and_heading() {
    fn content(text: &'static str, control: Widget) -> Widget {
        let heading = Semantics::new(Text::new(text))
            .header(true)
            .names_route(true);
        Semantics::new(Column::new([
            Widget::from(heading),
            Widget::from(Expanded::new(control)),
        ]))
        .scopes_route(true)
        .explicit_child_nodes(true)
        .into()
    }

    let app = WidgetsApp::new(SizedBox::shrink());
    let nav = app.controller();
    nav.set_home_widget(content(
        "Page 1",
        control(label("1"), {
            let nav = nav.clone();
            move || nav.push_route("/A").unwrap()
        }),
    ));
    nav.route("/A", {
        let nav = nav.clone();
        move || {
            content(
                "Page 2",
                control(label("2"), {
                    let nav = nav.clone();
                    move || nav.push_route("/B/C").unwrap()
                }),
            )
        }
    });
    nav.route("/B/C", || content("Page 3", label("3")));
    let mut rt = Runtime::new(app.into()).unwrap();
    let draw = |rt: &mut Runtime| {
        rt.run_frame(Constraints::tight(VIEW)).unwrap();
    };
    let inspect = |rt: &Runtime, expected| {
        let semantics = rt.tree().semantics();
        assert!(
            semantics
                .iter()
                .any(|(_, node)| node.state.annotation_flags.get(Flag::ScopesRoute) == Some(true))
        );
        let headings: Vec<_> = semantics
            .iter()
            .filter(|&(_, node)| {
                node.state.annotation_flags.get(Flag::NamesRoute) == Some(true)
                    && node.state.annotation_flags.get(Flag::Header) == Some(true)
            })
            .map(|(_, node)| node.label.as_deref().unwrap())
            .collect();
        assert_eq!(headings, [expected]);
    };
    draw(&mut rt);
    inspect(&rt, "Page 1");
    tap(&mut rt);
    draw(&mut rt);
    inspect(&rt, "Page 2");
    tap(&mut rt);
    draw(&mut rt);
    inspect(&rt, "Page 3");
}

#[test]
fn bulk_replacement_keeps_the_departing_top_secondary_animation_connected() {
    use incular_animation::LinearTween;
    use incular_widgets::SlideTransition;

    fn sliding(name: &'static str, child: Widget) -> Route {
        PageRouteBuilder::new(name, child)
            .transitions_builder(|primary, secondary, child| {
                let slide_out = SlideTransition::from_animation(
                    secondary.clone().drive(LinearTween {
                        begin: Offset::ZERO,
                        end: Offset::new(-1., 0.),
                    }),
                    child,
                );
                SlideTransition::from_animation(
                    primary.clone().drive(LinearTween {
                        begin: Offset::new(1., 0.),
                        end: Offset::ZERO,
                    }),
                    slide_out,
                )
            })
            .build()
    }
    let nav = Navigator::new();
    let go = {
        let nav = nav.clone();
        move || {
            let replace = {
                let nav = nav.clone();
                move || {
                    nav.push_and_remove_until(sliding("/B", label("B")), |_| false);
                }
            };
            nav.push(sliding("/A", control(label("A"), replace)));
        }
    };
    nav.push(sliding("/", control(label("/"), go)));
    let mut host = Host::mount(&nav);
    let origin = |host: &Host, name| {
        let tree = host.rt.tree();
        let item = tree.element_with_key(&Key::from(name)).unwrap();
        tree.element_local_to_global(item, Offset::ZERO, None)
            .unwrap()
    };

    let root_at_rest = origin(&host, "/");
    tap(&mut host.rt);
    host.frame(1);
    host.frame(1);
    host.frame(17);
    // The covered route stays mounted; the new route's barrier blocks its
    // semantics, as Flutter's BlockSemantics does.
    assert!(host.mounted("/") && visible(&host.rt, "A"));
    assert!(!host.mounted("B"));
    assert!(origin(&host, "/").x < root_at_rest.x);
    let a_during_push = origin(&host, "A");
    host.settle(18);
    let a_at_rest = origin(&host, "A");
    assert!(a_at_rest.x < a_during_push.x);

    tap(&mut host.rt);
    host.frame(550);
    host.frame(550);
    host.frame(566);
    assert!(!visible(&host.rt, "/"));
    assert!(host.mounted("A") && visible(&host.rt, "B"));
    assert!(origin(&host, "A").x < a_at_rest.x);
    host.settle(567);
    assert!(!visible(&host.rt, "/") && !visible(&host.rt, "A"));
    assert!(visible(&host.rt, "B"));
}

#[test]
fn two_bulk_pushes_keep_the_existing_offstage_widgets_until_the_last_push_settles() {
    for present_first in [false, true] {
        let nav = Navigator::new();
        let root = nav.push(page("root"));
        let mut host = Host::mount(&nav);
        for (index, name) in ["1", "2", "3"].into_iter().enumerate() {
            nav.push(page(name));
            host.settle(1 + (index as u64) * 550);
        }
        nav.push_and_remove_until(page("4"), |route| route.id == root);
        if present_first {
            host.frame(1651);
            host.frame(1651);
            host.frame(1751);
        }
        nav.push_and_remove_until(page("5"), |route| route.id == root);
        host.frame(1752);
        host.frame(1752);
        host.frame(1872);
        for name in ["1", "2", "3"] {
            assert!(
                host.mounted(name),
                "lost {name}, first push presented: {present_first}"
            );
        }
        assert!(!visible(&host.rt, "1") && !visible(&host.rt, "2"));
        assert!(visible(&host.rt, "5"));
        host.settle(1873);
        for name in ["1", "2", "3", "4"] {
            assert!(!host.mounted(name));
        }
        assert!(visible(&host.rt, "5"));
        assert!(host.mounted("root"));
    }
}
