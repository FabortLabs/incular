use std::{cell::RefCell, rc::Rc, sync::Arc, time::Duration};

use incular_config::{Constraints, TextDirection};
use incular_core::{Size, time::Instant};
use incular_navigation::{ModalRoute, Navigator, PageRouteBuilder, RouteRegistry, RouteSettings};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{Directionality, SizedBox, Text, Widget, internal::Key};
use serde_json::{Value, json};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

struct Host {
    runtime: Runtime,
    outlet: Rc<RefCell<RouteOutlet>>,
    clock: Instant,
}

impl Host {
    fn mount(navigator: &Navigator) -> Self {
        let mut runtime =
            Runtime::new(Directionality::new(TextDirection::Ltr, SizedBox::shrink()).into())
                .unwrap();
        let outlet = Rc::new(RefCell::new(RouteOutlet::new(
            navigator,
            &runtime.spawner().scope(),
        )));
        runtime
            .register_builder(runtime.tree().root().unwrap(), {
                let outlet = outlet.clone();
                move || Directionality::new(TextDirection::Ltr, outlet.borrow().widget()).into()
            })
            .unwrap();
        let clock = Instant::now();
        runtime
            .run_frame_at(Constraints::tight(VIEW), clock)
            .unwrap();
        RouteOutlet::attach(&outlet, &mut runtime).unwrap();
        let mut host = Self {
            runtime,
            outlet,
            clock,
        };
        host.settle(0);
        host
    }

    fn settle(&mut self, millis: u64) {
        for time in [millis, millis, millis + 500, millis + 516] {
            RouteOutlet::present_frame_at(
                &self.outlet,
                &mut self.runtime,
                Constraints::tight(VIEW),
                self.clock + Duration::from_millis(time),
            )
            .unwrap();
            self.runtime.tree().verify_invariants().unwrap();
        }
    }

    fn visible(&self, expected: &str) {
        let tree = self.runtime.tree();
        for name in ["/", "/A", "/B", "/C", "/D"] {
            let count = tree
                .semantics()
                .iter()
                .filter(|(_, node)| node.label.as_deref() == Some(name))
                .count();
            assert_eq!(count, usize::from(name == expected), "visible label {name}");
        }
    }

    fn in_page<T>(
        &self,
        name: &str,
        operation: impl FnOnce(&incular_widgets::BuildContext<'_>) -> T,
    ) -> T {
        let tree = self.runtime.tree();
        let element = tree
            .element_with_key(&Key::from(name))
            .expect("mounted route label");
        tree.with_element_context(element, operation).unwrap()
    }
}

fn exercise_named_arguments(use_mounted_lookup: bool) {
    let navigator = Navigator::new();
    let registry = RouteRegistry::new();
    let calls = Rc::new(RefCell::new(Vec::<(String, Value)>::new()));
    registry.set_on_generate_route({
        let calls = calls.clone();
        move |settings| {
            let name = settings.name_option()?;
            calls
                .borrow_mut()
                .push((name.into(), settings.raw_arguments().clone()));
            Some(
                PageRouteBuilder::new(name, Widget::from(Text::new(name)).with_key(name))
                    .settings(settings.clone())
                    .build(),
            )
        }
    });

    let root = registry.navigate(&navigator, "/").expect("generated root");
    let mut host = Host::mount(&navigator);
    host.visible("/");
    assert_eq!(calls.take(), [("/".into(), Value::Null)]);

    let mut previous = "/";
    for (index, (to, argument)) in [
        ("/A", "pushNamed"),
        ("/B", "popAndPushNamed"),
        ("/C", "pushNamedAndRemoveUntil"),
        ("/D", "pushReplacementNamed"),
    ]
    .into_iter()
    .enumerate()
    {
        let acting = if use_mounted_lookup {
            host.in_page(previous, Navigator::of)
        } else {
            navigator.clone()
        };
        let settings = RouteSettings::new(to).with_arguments(&argument).unwrap();
        let pending = match index {
            0 => registry.navigate_with_settings::<()>(&acting, settings),
            1 => registry.pop_and_navigate_with_settings::<()>(&acting, settings),
            2 => {
                registry.navigate_and_remove_until_with_settings::<()>(&acting, settings, |route| {
                    route.id == root
                })
            }
            3 => registry.navigate_replacement_with_settings::<()>(&acting, settings),
            _ => unreachable!(),
        }
        .expect("generated destination");
        host.settle(550 * (index as u64 + 1));
        host.visible(to);
        assert_eq!(calls.take(), [(to.into(), json!(argument))]);
        let routes = navigator.routes();
        assert_eq!(routes.len(), 2);
        assert_eq!(routes[0].id, root);
        assert_eq!(routes[1].id, pending.id());
        assert_eq!(
            host.in_page(to, |context| ModalRoute::settings_of(context)
                .unwrap()
                .raw_arguments()
                .clone()),
            json!(argument)
        );
        previous = to;
    }
}

/// navigator_test.dart:2601
#[test]
fn named_route_arguments_reach_the_generator_via_mounted_navigator_lookup() {
    exercise_named_arguments(true);
}

/// navigator_test.dart:2670
#[test]
fn named_route_arguments_reach_the_generator_via_navigator_handle() {
    exercise_named_arguments(false);
}

#[test]
fn named_route_generation_preserves_opaque_arguments_and_leaves_unresolved_history_intact() {
    let navigator = Navigator::new();
    let registry = RouteRegistry::new();
    let object = Arc::new(vec![1_u32, 2, 3]);
    registry.set_on_generate_route({
        let object = object.clone();
        move |settings| {
            let name = settings.name_option()?;
            if name != "/A" {
                return None;
            }
            assert!(Arc::ptr_eq(
                &settings.shared_arguments::<Vec<u32>>().unwrap(),
                &object
            ));
            Some(
                PageRouteBuilder::new(name, Widget::from(Text::new(name)).with_key(name))
                    .settings(settings.clone())
                    .build(),
            )
        }
    });
    let a = registry
        .navigate_with_settings::<()>(
            &navigator,
            RouteSettings::new("/A").with_shared_arguments(object.clone()),
        )
        .unwrap();
    let host = Host::mount(&navigator);
    host.visible("/A");
    let mounted = host.in_page("/A", |ctx| {
        ModalRoute::settings_of(ctx)
            .unwrap()
            .shared_arguments::<Vec<u32>>()
            .unwrap()
    });
    assert!(Arc::ptr_eq(&mounted, &object));
    let missing = RouteSettings::new("/missing");
    assert!(
        registry
            .pop_and_navigate_with_settings::<()>(&navigator, missing.clone())
            .is_none()
    );
    assert!(
        registry
            .navigate_replacement_with_settings::<()>(&navigator, missing.clone())
            .is_none()
    );
    assert!(
        registry
            .navigate_and_remove_until_with_settings::<()>(&navigator, missing, |_| panic!())
            .is_none()
    );
    assert!(!a.is_complete());
    assert_eq!(navigator.current().unwrap().id, a.id());
}
