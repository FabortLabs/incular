use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use incular_config::Constraints;
use incular_core::{Code, KeyboardEvent, KeyboardKey, NamedKey, Size, time::Instant};
use incular_navigation::{
    GeneralDialog, GeneralDialogError, NavigationEvent, Navigator, Route, RouteId,
};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{SizedBox, Stack, Widget};

struct Fixture {
    navigator: Navigator,
    nested: Option<Navigator>,
    home: RouteId,
    runtime: Runtime,
    outlet: Rc<RefCell<RouteOutlet>>,
    constraints: Constraints,
    start: Instant,
}

impl Fixture {
    fn new(nested: bool) -> Self {
        let navigator = Navigator::new();
        let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
        let scope = runtime.spawner().scope();
        let outlet = Rc::new(RefCell::new(RouteOutlet::new(&navigator, &scope)));
        let home_widget = Widget::from(SizedBox::expand()).with_key("home");
        let inner = nested.then(|| {
            let inner = Navigator::new();
            inner.push(Route::new("/inner-home", home_widget.clone()));
            let inner_outlet = Rc::new(RefCell::new(RouteOutlet::new(&inner, &scope)));
            (inner, inner_outlet)
        });
        let home = navigator.push(Route::new(
            "/home",
            match &inner {
                Some((_, inner_outlet)) => RouteOutlet::nested_widget(inner_outlet),
                None => home_widget,
            },
        ));
        runtime
            .register_builder(runtime.tree().root().unwrap(), {
                let outlet = outlet.clone();
                move || Stack::new([outlet.borrow().widget()]).into()
            })
            .unwrap();
        let constraints = Constraints::tight(Size::new(320., 240.));
        let start = Instant::now();
        runtime.run_frame_at(constraints, start).unwrap();
        RouteOutlet::attach(&outlet, &mut runtime).unwrap();
        let nested = inner.map(|(navigator, inner_outlet)| {
            RouteOutlet::attach_nested(&outlet, &inner_outlet).unwrap();
            navigator
        });
        let mut this = Self {
            navigator,
            nested,
            home,
            runtime,
            outlet,
            constraints,
            start,
        };
        this.draw(1);
        this
    }

    fn draw(&mut self, ms: u64) {
        RouteOutlet::present_frame_at(
            &self.outlet,
            &mut self.runtime,
            self.constraints,
            self.start + Duration::from_millis(ms),
        )
        .unwrap();
    }

    fn show(&self, dialog: GeneralDialog) -> Result<RouteId, GeneralDialogError> {
        let tree = self.runtime.tree();
        let origin = tree.element_with_key(&"home".into()).unwrap();
        tree.with_element_context(origin, |context| dialog.show::<()>(context))
            .unwrap()
            .map(|pending| pending.id())
    }
}

fn dialog() -> GeneralDialog {
    GeneralDialog::new(Widget::from(SizedBox::square(80.)).with_key("dialog"))
}

fn verify_escape(dismissible: bool) {
    let mut fixture = Fixture::new(false);
    let configuration = dialog().barrier_label("Dismiss");
    let id = fixture
        .show(if dismissible {
            configuration.barrier_dismissible(true)
        } else {
            configuration
        })
        .unwrap();
    fixture.draw(2);
    fixture.draw(203);
    let key = "dialog".into();
    let mounted = fixture.runtime.tree().element_with_key(&key).unwrap();

    for event in [
        KeyboardEvent::key_down(KeyboardKey::Named(NamedKey::Escape), Code::Escape),
        KeyboardEvent::key_up(KeyboardKey::Named(NamedKey::Escape), Code::Escape),
    ] {
        let _ = fixture.runtime.dispatch_keyboard_event(event);
    }
    fixture.draw(204);
    fixture.draw(405);

    if dismissible {
        assert_eq!(fixture.navigator.current().unwrap().id, fixture.home);
        assert!(fixture.runtime.tree().element_with_key(&key).is_none());
    } else {
        assert_eq!(fixture.navigator.current().unwrap().id, id);
        assert_eq!(fixture.runtime.tree().element_with_key(&key), Some(mounted));
    }
}

/// routes_test.dart:2580
#[test]
fn escape_dismisses_a_mounted_dialog_with_a_dismissible_barrier() {
    verify_escape(true);
}

/// routes_test.dart:2602
#[test]
fn escape_does_not_dismiss_a_mounted_dialog_with_the_default_barrier() {
    verify_escape(false);
}

fn observe_modal_pushes(
    navigator: &Navigator,
) -> (Rc<Cell<usize>>, incular_navigation::NavigatorObserver) {
    let count = Rc::new(Cell::new(0));
    let observer = navigator.observe({
        let count = count.clone();
        move |event| {
            if matches!(event, NavigationEvent::Pushed { route } if route.presentation.barrier().is_some()) {
                count.set(count.get() + 1);
            }
        }
    });
    (count, observer)
}

/// routes_test.dart:1088
#[test]
fn a_dialog_opened_from_a_nested_route_uses_the_root_by_default() {
    let mut fixture = Fixture::new(true);
    let (outer_count, _outer) = observe_modal_pushes(&fixture.navigator);
    let (inner_count, _inner) = observe_modal_pushes(fixture.nested.as_ref().unwrap());
    let id = fixture
        .show(dialog().transition_duration(Duration::ZERO))
        .unwrap();
    assert_eq!((outer_count.get(), inner_count.get()), (1, 0));
    assert_eq!(fixture.navigator.current().unwrap().id, id);
    fixture.draw(2);
    assert!(
        fixture
            .runtime
            .tree()
            .element_with_key(&"dialog".into())
            .is_some()
    );
}

/// routes_test.dart:1127
#[test]
fn opting_out_of_the_root_pushes_only_to_the_nested_navigator() {
    let mut fixture = Fixture::new(true);
    let (outer_count, _outer) = observe_modal_pushes(&fixture.navigator);
    let (inner_count, _inner) = observe_modal_pushes(fixture.nested.as_ref().unwrap());
    let id = fixture
        .show(
            dialog()
                .use_root_navigator(false)
                .transition_duration(Duration::ZERO),
        )
        .unwrap();
    assert_eq!((outer_count.get(), inner_count.get()), (0, 1));
    assert_eq!(fixture.navigator.current().unwrap().id, fixture.home);
    assert_eq!(fixture.nested.as_ref().unwrap().current().unwrap().id, id);
    fixture.draw(2);
    assert!(
        fixture
            .runtime
            .tree()
            .element_with_key(&"dialog".into())
            .is_some()
    );
}

/// routes_test.dart:1169; check exact defaults, not only that they exist.
#[test]
fn the_default_route_has_a_half_black_unlabeled_barrier_and_200ms_transitions() {
    let mut fixture = Fixture::new(true);
    let (outer_count, _outer) = observe_modal_pushes(&fixture.navigator);
    fixture.show(dialog()).unwrap();
    assert_eq!(outer_count.get(), 1);

    let route = fixture.navigator.current().unwrap();
    let barrier = route.presentation.barrier().unwrap();
    assert!(!barrier.dismissible);
    assert_eq!(barrier.color.to_argb32(), 0x80000000);
    assert_eq!(barrier.label, None);
    let animation = route.transition.animation().unwrap();
    assert_eq!(animation.duration(), Duration::from_millis(200));
    assert_eq!(
        animation.reverse_duration(),
        Some(Duration::from_millis(200))
    );
    fixture.draw(2);
    fixture.draw(102);
    assert!((animation.value() - 0.5).abs() < 0.0001);
    fixture.draw(203);
    assert!(animation.is_completed());
}

#[test]
fn a_dismissible_dialog_requires_a_label_without_pushing_any_route() {
    let fixture = Fixture::new(false);
    let (count, _observer) = observe_modal_pushes(&fixture.navigator);
    assert_eq!(
        fixture.show(dialog().barrier_dismissible(true)),
        Err(GeneralDialogError::MissingBarrierLabel),
    );
    assert_eq!(count.get(), 0);
    assert_eq!(fixture.navigator.current().unwrap().id, fixture.home);
}

#[test]
fn the_dialog_inherits_the_selected_navigators_focus_policy_unless_overridden() {
    for (override_focus, expected) in [(None, false), (Some(true), true), (Some(false), false)] {
        let fixture = Fixture::new(true);
        fixture.navigator.set_request_focus(false);
        fixture.nested.as_ref().unwrap().set_request_focus(true);
        let configuration = match override_focus {
            Some(value) => dialog().request_focus(value),
            None => dialog(),
        };
        fixture.show(configuration).unwrap();
        let route = fixture.navigator.current().unwrap();
        assert_eq!(fixture.navigator.route_requests_focus(&route), expected);
    }
}
