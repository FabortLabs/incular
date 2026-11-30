use std::{cell::RefCell, rc::Rc};

use incular_config::Constraints;
use incular_core::Size;
use incular_navigation::{
    NavigationEvent, Navigator, NavigatorObserver, NavigatorObserverCallbacks, Route,
};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{Align, Alignment, GlobalKey, SizedBox, Stack, Widget, internal::Key};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

#[derive(Clone)]
struct MountedOutlet {
    navigator: Navigator,
    outlet: Rc<RefCell<RouteOutlet>>,
}

impl MountedOutlet {
    fn new(runtime: &Runtime, observer: &NavigatorObserver, root: &str) -> Self {
        let mounted = Self::empty(runtime, observer);
        mounted.navigator.push(Route::new(root, SizedBox::expand()));
        mounted
    }

    fn empty(runtime: &Runtime, observer: &NavigatorObserver) -> Self {
        let navigator = Navigator::new();
        let outlet = Rc::new(RefCell::new(
            RouteOutlet::new(&navigator, &runtime.spawner().scope())
                .with_observers([observer.clone()]),
        ));
        Self { navigator, outlet }
    }

    fn widget(&self, global: Option<&GlobalKey>) -> Widget {
        let child = self.outlet.borrow().widget();
        if let Some(key) = global {
            Widget::from(Stack::new([child])).with_key(key.clone())
        } else {
            child
        }
    }
}

#[derive(Clone)]
struct SelectedOutlet {
    outlet: MountedOutlet,
    global: Option<GlobalKey>,
    nested_under_align: bool,
}

fn render(runtime: &mut Runtime, next: Option<SelectedOutlet>) {
    let child = next.map(|choice| {
        let widget = choice.outlet.widget(choice.global.as_ref());
        if choice.nested_under_align {
            Align::new(Alignment::CENTER, widget).into()
        } else {
            widget
        }
    });
    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root, Stack::new(child).into())
        .unwrap();
    runtime.run_frame(Constraints::tight(VIEW)).unwrap();
    runtime.tree().verify_invariants().unwrap();
}

fn current(observer: &NavigatorObserver) -> Option<String> {
    observer.navigator()?.current().map(|route| route.name)
}

/// navigator_test.dart:4975
#[test]
fn the_same_observer_tracks_rebuilt_and_reinserted_navigator_outlets() {
    let events: Rc<RefCell<Vec<String>>> = Rc::default();
    let observer = NavigatorObserver::new({
        let events = events.clone();
        move |event| {
            if let NavigationEvent::Pushed { route, .. } = event {
                events.borrow_mut().push(route.name);
            }
        }
    });

    let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
    let unkeyed = MountedOutlet::new(&runtime, &observer, "unkeyed");
    let replacement = MountedOutlet::new(&runtime, &observer, "replacement");
    let _never_mounted = replacement.widget(None);
    assert!(!observer.is_active());

    render(
        &mut runtime,
        Some(SelectedOutlet {
            outlet: unkeyed.clone(),
            global: None,
            nested_under_align: false,
        }),
    );
    assert_eq!(current(&observer).as_deref(), Some("unkeyed"));

    render(
        &mut runtime,
        Some(SelectedOutlet {
            outlet: replacement.clone(),
            global: None,
            nested_under_align: true,
        }),
    );
    assert_eq!(current(&observer).as_deref(), Some("replacement"));
    unkeyed
        .navigator
        .push(Route::new("discarded source", SizedBox::shrink()));
    replacement
        .navigator
        .push(Route::new("live replacement", SizedBox::shrink()));
    assert_eq!(events.take(), ["live replacement"]);

    render(&mut runtime, None);
    assert!(observer.navigator().is_none());
    replacement
        .navigator
        .push(Route::new("detached replacement", SizedBox::shrink()));
    assert!(events.borrow().is_empty());

    let keyed = MountedOutlet::new(&runtime, &observer, "keyed");
    let global = GlobalKey::new();
    let choice = SelectedOutlet {
        outlet: keyed.clone(),
        global: Some(global.clone()),
        nested_under_align: false,
    };
    render(&mut runtime, Some(choice.clone()));
    let element_key = Key::from(global);
    let element = runtime.tree().element_with_key(&element_key).unwrap();
    let parent = runtime.tree().parent(element).unwrap();
    assert_eq!(current(&observer).as_deref(), Some("keyed"));

    render(
        &mut runtime,
        Some(SelectedOutlet {
            nested_under_align: true,
            ..choice
        }),
    );
    assert_eq!(runtime.tree().element_with_key(&element_key), Some(element));
    assert_ne!(runtime.tree().parent(element), Some(parent));
    assert_eq!(current(&observer).as_deref(), Some("keyed"));
    keyed
        .navigator
        .push(Route::new("live keyed", SizedBox::shrink()));
    assert_eq!(events.take(), ["live keyed"]);

    drop(runtime);
    assert!(!observer.is_active());
}

#[test]
fn an_obsolete_observer_mount_cannot_detach_a_new_owner() {
    let old = Navigator::new();
    let new = Navigator::new();
    let events: Rc<RefCell<Vec<String>>> = Rc::default();
    let observer = NavigatorObserver::new({
        let events = events.clone();
        move |event| {
            if let NavigationEvent::Pushed { route, .. } = event {
                events.borrow_mut().push(route.name);
            }
        }
    });

    let stale = observer.bind_mounted(&old);
    let active = observer.bind_mounted(&new);
    drop(stale);
    assert!(observer.is_active());
    old.push(Route::new("stale", SizedBox::shrink()));
    new.push(Route::new("new", SizedBox::shrink()));
    assert_eq!(events.take(), ["new"]);
    assert_eq!(current(&observer).as_deref(), Some("new"));

    drop(active);
    assert!(!observer.is_active());
    new.push(Route::new("detached", SizedBox::shrink()));
    assert!(events.borrow().is_empty());
}

type CallbackLog = Rc<RefCell<Vec<(Kind, String, Option<String>)>>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Push,
    Top,
    GestureStart,
    GestureStop,
}

struct CustomObserver(CallbackLog);

impl CustomObserver {
    fn record(&self, kind: Kind, route: &Route, previous: Option<&Route>) {
        self.0.borrow_mut().push((
            kind,
            route.name.clone(),
            previous.map(|route| route.name.clone()),
        ));
    }
}

impl NavigatorObserverCallbacks for CustomObserver {
    fn did_push(&self, route: &Route, previous: Option<&Route>) {
        self.record(Kind::Push, route, previous);
    }

    fn did_change_top(&self, top: &Route, previous: Option<&Route>) {
        self.record(Kind::Top, top, previous);
    }

    fn did_start_user_gesture(&self, route: &Route, previous: Option<&Route>) {
        self.record(Kind::GestureStart, route, previous);
    }

    fn did_stop_user_gesture(&self) {
        self.0
            .borrow_mut()
            .push((Kind::GestureStop, String::new(), None));
    }
}

fn callback(kind: Kind, route: &str, previous: Option<&str>) -> (Kind, String, Option<String>) {
    (kind, route.to_owned(), previous.map(str::to_owned))
}

/// navigator_test.dart:5146
#[test]
fn a_custom_observer_survives_remount_and_keyed_reparenting() {
    let records = CallbackLog::default();
    let observer = NavigatorObserver::from_callbacks(CustomObserver(records.clone()));
    let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
    let initial = MountedOutlet::empty(&runtime, &observer);
    let replacement = MountedOutlet::empty(&runtime, &observer);
    let keyed = MountedOutlet::empty(&runtime, &observer);
    let mount = |outlet: &MountedOutlet, global, nested_under_align| SelectedOutlet {
        outlet: outlet.clone(),
        global,
        nested_under_align,
    };
    let initialize = |outlet: &MountedOutlet, name| {
        assert!(observer.is_active());
        assert!(current(&observer).is_none());
        outlet.navigator.push(Route::new(name, SizedBox::expand()));
        assert_eq!(
            records.take(),
            [
                callback(Kind::Push, name, None),
                callback(Kind::Top, name, None)
            ]
        );
        assert_eq!(current(&observer).as_deref(), Some(name));
    };

    render(&mut runtime, Some(mount(&initial, None, false)));
    initialize(&initial, "initial");
    render(&mut runtime, Some(mount(&replacement, None, true)));
    initialize(&replacement, "replacement");
    initial
        .navigator
        .push(Route::new("obsolete", SizedBox::shrink()));
    assert!(records.borrow().is_empty());

    render(&mut runtime, None);
    assert!(!observer.is_active());
    replacement
        .navigator
        .push(Route::new("unmounted", SizedBox::shrink()));
    assert!(records.borrow().is_empty());

    let global = GlobalKey::new();
    let tree_key = Key::from(global.clone());
    render(
        &mut runtime,
        Some(mount(&keyed, Some(global.clone()), false)),
    );
    initialize(&keyed, "keyed");
    let element = runtime.tree().element_with_key(&tree_key).unwrap();
    let parent = runtime.tree().parent(element);
    render(&mut runtime, Some(mount(&keyed, Some(global), true)));
    assert_eq!(runtime.tree().element_with_key(&tree_key), Some(element));
    assert_ne!(runtime.tree().parent(element), parent);
    assert_eq!(current(&observer).as_deref(), Some("keyed"));
    assert!(
        records.borrow().is_empty(),
        "must not replay the initial push"
    );

    keyed.navigator.push(Route::new("new", SizedBox::shrink()));
    keyed.navigator.did_start_user_gesture();
    keyed.navigator.did_start_user_gesture();
    keyed.navigator.did_stop_user_gesture();
    keyed.navigator.did_stop_user_gesture();
    assert_eq!(
        records.take(),
        [
            callback(Kind::Push, "new", Some("keyed")),
            callback(Kind::Top, "new", Some("keyed")),
            callback(Kind::GestureStart, "new", Some("keyed")),
            callback(Kind::GestureStop, "", None),
        ]
    );
}
