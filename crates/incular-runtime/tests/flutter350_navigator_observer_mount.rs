use std::{cell::RefCell, rc::Rc};

use incular_config::Constraints;
use incular_core::Size;
use incular_navigation::{NavigationEvent, Navigator, NavigatorObserver, Route};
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
        let navigator = Navigator::new();
        navigator.push(Route::new(root, SizedBox::expand()));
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
