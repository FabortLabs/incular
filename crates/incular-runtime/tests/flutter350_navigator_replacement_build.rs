use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::Constraints;
use incular_core::{Size, time::Instant};
use incular_navigation::{ModalRoute, Navigator, PageRouteBuilder};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{Builder, SizedBox, Stack, Widget};

/// navigator_test.dart:2394
#[test]
fn route_pages_do_not_rebuild_when_replacement_animations_advance_or_complete() {
    let navigator = Navigator::new();
    let log = Rc::new(RefCell::new(Vec::new()));
    let page = |name: &'static str| {
        let log = log.clone();
        PageRouteBuilder::new(
            name,
            Widget::from(Builder::new(move |context| {
                let can_pop =
                    ModalRoute::can_pop_of(context).expect("the builder sees its own modal route");
                log.borrow_mut().push((name, can_pop));
                SizedBox::expand().into()
            }))
            .with_key(name),
        )
        .build()
    };
    navigator.push(page("page 1"));

    let constraints = Constraints::tight(Size::new(200., 150.));
    let start = Instant::now();
    let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
    let outlet = Rc::new(RefCell::new(RouteOutlet::new(
        &navigator,
        &runtime.spawner().scope(),
    )));
    let root = runtime.tree().root().unwrap();
    runtime
        .register_builder(root, {
            let outlet = outlet.clone();
            move || Stack::new([outlet.borrow().widget()]).into()
        })
        .unwrap();
    runtime.run_frame_at(constraints, start).unwrap();
    RouteOutlet::attach(&outlet, &mut runtime).unwrap();
    let present = |runtime: &mut Runtime, ms| {
        RouteOutlet::present_frame_at(
            &outlet,
            runtime,
            constraints,
            start + Duration::from_millis(ms),
        )
        .unwrap();
    };
    present(&mut runtime, 1);
    let mut expected = vec![("page 1", false)];
    assert_eq!(*log.borrow(), expected);
    let initial_key = "page 1".into();
    let first_element = runtime.tree().element_with_key(&initial_key).unwrap();

    for (name, begin, advance) in [("page 2", 2, 150), ("page 3", 153, 200)] {
        let replacement = page(name);
        let animation = replacement.transition.animation().unwrap();
        navigator.replace(replacement).unwrap();
        assert_eq!(
            *log.borrow(),
            expected,
            "the replacement builds at presentation"
        );
        present(&mut runtime, begin);
        if name == "page 2" {
            assert_eq!(
                runtime.tree().element_with_key(&initial_key),
                Some(first_element),
                "the retiring page is the same mounted element during the transition",
            );
        }
        expected.push((name, false));
        assert_eq!(*log.borrow(), expected);
        let key = name.into();
        let mounted = runtime
            .tree()
            .element_with_key(&key)
            .expect("replacement page is mounted");
        present(&mut runtime, begin + advance);
        assert!(animation.value() > 0. && animation.value() < 1.);
        assert_eq!(*log.borrow(), expected);
        assert_eq!(runtime.tree().element_with_key(&key), Some(mounted));
        if name == "page 3" {
            present(&mut runtime, begin + 301);
            assert!(animation.is_completed());
            assert_eq!(*log.borrow(), expected);
            assert_eq!(runtime.tree().element_with_key(&key), Some(mounted));
        }
    }
}
