use std::{cell::RefCell, rc::Rc};

use incular_config::Constraints;
use incular_core::Size;
use incular_navigation::{
    LocalHistoryEntry, Navigator, Route, RouteAnnouncement, RouteId, RouteLifecycle,
    RoutePresentation, RouteRegistry,
};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{SizedBox, Stack, Widget, internal::Key};

type Log = Rc<RefCell<Vec<String>>>;

fn tracked(name: &'static str, log: &Log) -> Route {
    Route::new(name, Widget::from(SizedBox::expand()).with_key(name))
        .presentation(RoutePresentation::Page {
            opaque: true,
            maintain_state: false,
            fullscreen_dialog: false,
        })
        .on_lifecycle({
            let log = log.clone();
            move |event| {
                let action = match event {
                    RouteLifecycle::Installed => "install".to_owned(),
                    RouteLifecycle::Added => "didAdd".to_owned(),
                    RouteLifecycle::Pushed => "didPush".to_owned(),
                    RouteLifecycle::Replaced(previous) => format!("didReplace {}", previous.name),
                    RouteLifecycle::Popped { result, .. } => {
                        let result = result
                            .map(|value| value.downcast_ref::<String>().expect("the typed result"))
                            .map_or("null", String::as_str);
                        format!("didPop {result}")
                    }
                    RouteLifecycle::Disposed => "dispose".to_owned(),
                };
                log.borrow_mut().push(format!("{name}: {action}"));
            }
        })
        .on_announcement({
            let log = log.clone();
            move |event| {
                let action = match event {
                    RouteAnnouncement::NextChanged(next) => format!(
                        "didChangeNext {}",
                        next.as_ref().map_or("null", |route| route.name.as_str())
                    ),
                    RouteAnnouncement::PoppedNext(next) => format!("didPopNext {}", next.name),
                    RouteAnnouncement::PreviousChanged(_) => return,
                };
                log.borrow_mut().push(format!("{name}: {action}"));
            }
        })
}

struct Host {
    nav: Navigator,
    runtime: Runtime,
    outlet: Rc<RefCell<RouteOutlet>>,
    log: Log,
}

fn bounds() -> Constraints {
    Constraints::tight(Size::new(240., 160.))
}

impl Host {
    fn new(root: &'static str) -> Self {
        let nav = Navigator::new();
        let log: Log = Rc::default();
        let registry = RouteRegistry::new();
        registry.set_on_generate_route({
            let log = log.clone();
            move |_| Some(tracked(root, &log))
        });
        registry.initialize_named_routes(&nav, "/").unwrap();
        let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
        let outlet = Rc::new(RefCell::new(RouteOutlet::new(
            &nav,
            &runtime.spawner().scope(),
        )));
        runtime
            .register_builder(runtime.tree().root().unwrap(), {
                let outlet = outlet.clone();
                move || Stack::new([outlet.borrow().widget()]).into()
            })
            .unwrap();
        runtime.run_frame(bounds()).unwrap();
        RouteOutlet::attach(&outlet, &mut runtime).unwrap();
        let mut host = Self {
            nav,
            runtime,
            outlet,
            log,
        };
        host.frame();
        assert!(host.mounted(root));
        host
    }

    fn frame(&mut self) {
        RouteOutlet::present_frame(&self.outlet, &mut self.runtime, bounds()).unwrap();
        self.runtime.tree().verify_invariants().unwrap();
    }

    fn expect(&self, expected: &[&str]) {
        assert_eq!(std::mem::take(&mut *self.log.borrow_mut()), expected);
    }

    fn startup(&self, name: &str) {
        self.expect(&[
            &format!("{name}: install"),
            &format!("{name}: didAdd"),
            &format!("{name}: didChangeNext null"),
        ]);
    }

    fn push(&mut self, name: &'static str, previous: &str) -> RouteId {
        let id = self
            .nav
            .push_with_result::<String>(tracked(name, &self.log))
            .id();
        self.expect(&[
            &format!("{name}: install"),
            &format!("{name}: didPush"),
            &format!("{name}: didChangeNext null"),
            &format!("{previous}: didChangeNext {name}"),
        ]);
        self.frame();
        assert!(self.mounted(name));
        assert!(
            !self.mounted(previous),
            "the covered route does not maintain its visual"
        );
        self.expect(&[]);
        id
    }

    fn pop(&mut self, name: &str, survivor: &str, result: &str) {
        assert_eq!(
            self.nav.pop_with_result(result.to_owned()).unwrap().name,
            name
        );
        self.expect(&[
            &format!("{name}: didPop {result}"),
            &format!("{survivor}: didPopNext {name}"),
        ]);
        assert!(
            self.mounted(name),
            "disposal waits for the next visual frame"
        );
        self.frame();
        self.expect(&[&format!("{name}: dispose")]);
        assert!(!self.mounted(name));
        assert!(self.mounted(survivor));
    }

    fn mounted(&self, label: &str) -> bool {
        self.runtime
            .tree()
            .element_with_key(&Key::from(label))
            .is_some()
    }

    fn finish(self, expected: &[&str]) {
        let Self {
            nav,
            runtime,
            outlet,
            log,
        } = self;
        drop(runtime);
        drop(outlet);
        drop(nav);
        assert_eq!(*log.borrow(), expected);
    }
}

#[test]
fn pushed_replaced_and_popped_routes_report_lifecycle_before_visual_disposal() {
    let mut host = Host::new("initial");
    host.startup("initial");
    let second = host.push("second", "initial");
    host.push("third", "second");
    host.nav
        .replace_route_with_pending_result::<String>(second, tracked("two", &host.log))
        .unwrap();
    host.expect(&[
        "two: install",
        "two: didReplace second",
        "two: didChangeNext third",
        "initial: didChangeNext two",
        "second: dispose",
    ]);
    host.frame();
    host.expect(&[]);
    host.pop("third", "two", "hello");
    host.pop("two", "initial", "good bye");
    host.finish(&["initial: dispose"]);
}

#[test]
fn removing_a_covered_route_notifies_its_new_neighbor_and_disposes_without_a_pop() {
    let mut host = Host::new("first");
    host.startup("first");
    let second = host.push("second", "first");
    host.push("third", "second");
    assert_eq!(host.nav.remove_route_below(second).unwrap().name, "first");
    host.expect(&["first: dispose"]);
    host.frame();
    host.expect(&[]);
    host.pop("third", "second", "good bye");

    host.push("three", "second");
    let four = host.push("four", "three");
    assert_eq!(host.nav.remove_route_below(four).unwrap().name, "three");
    host.expect(&["second: didChangeNext four", "three: dispose"]);
    host.frame();
    host.expect(&[]);
    host.pop("four", "second", "the end");
    host.finish(&["second: dispose"]);
}

#[test]
fn replace_below_and_pop_until_uses_the_actual_replacement_lifetime() {
    let mut host = Host::new("A");
    host.startup("A");
    host.push("B", "A");
    let c = host.push("C", "B");
    assert_eq!(host.nav.current().unwrap().id, c);
    assert_eq!(
        host.nav
            .replace_route_below(c, tracked("b", &host.log))
            .unwrap()
            .name,
        "B"
    );
    let replacement = host.nav.routes()[1].id;
    host.expect(&[
        "b: install",
        "b: didReplace B",
        "b: didChangeNext C",
        "A: didChangeNext b",
        "B: dispose",
    ]);
    host.frame();
    host.expect(&[]);
    assert!(host.nav.pop_until(|route| route.id == replacement));
    host.expect(&["C: didPop null", "b: didPopNext C"]);
    host.frame();
    host.expect(&["C: dispose"]);
    assert!(host.mounted("b"));
    host.finish(&["b: dispose", "A: dispose"]);
}

#[test]
fn pop_until_notifies_each_local_pop_before_removing_its_local_entry() {
    let mut host = Host::new("A");
    let root = host.nav.current().unwrap().id;
    for number in 0..2 {
        assert!(host.nav.add_local_history_entry(
            root,
            LocalHistoryEntry::new({
                let log = host.log.clone();
                move || log.borrow_mut().push(format!("A: onRemove {number}"))
            })
        ));
    }
    assert!(
        host.nav
            .pop_until(|route| !host.nav.will_handle_pop_internally(route.id))
    );
    host.expect(&[
        "A: install",
        "A: didAdd",
        "A: didChangeNext null",
        "A: didPop null",
        "A: onRemove 1",
        "A: didPop null",
        "A: onRemove 0",
    ]);
    host.frame();
    host.expect(&[]);
    assert_eq!(host.nav.current().unwrap().id, root);
    assert!(
        host.nav
            .pop_until(|route| !host.nav.will_handle_pop_internally(route.id))
    );
    host.expect(&[]);
    host.finish(&["A: dispose"]);
}
