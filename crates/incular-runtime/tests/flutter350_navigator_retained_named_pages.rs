use std::{cell::Cell, rc::Rc};

use incular_config::Constraints;
use incular_core::Size;
use incular_runtime::Runtime;
use incular_widgets::{Text, Widget, WidgetsApp};

fn draw(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
}

fn page(label: &'static str, builds: Rc<Cell<usize>>) -> Widget {
    Widget::stateful_builder(Rc::new(Cell::new(0)), move |_| {
        builds.set(builds.get() + 1);
        Text::new(label).into()
    })
    .with_key(label)
}

fn visible(runtime: &Runtime, label: &str) -> bool {
    runtime
        .tree()
        .semantics()
        .iter()
        .any(|(_, node)| node.label.as_deref() == Some(label))
}

/// navigator_test.dart:3007
#[test]
fn pushing_an_opaque_named_route_retains_the_covered_page_without_rebuilding_it() {
    let home_builds = Rc::new(Cell::new(0));
    let next_builds = Rc::new(Cell::new(0));
    let app = WidgetsApp::new(page("home", home_builds.clone())).route("/a", {
        let next_builds = next_builds.clone();
        move || page("next", next_builds.clone())
    });
    let controller = app.controller();
    let mut runtime = Runtime::new(app.into()).unwrap();
    draw(&mut runtime);
    let home_key = "home".into();
    let home = runtime.tree().element_with_key(&home_key).unwrap();
    assert_eq!([home_builds.get(), next_builds.get()], [1, 0]);
    assert!(visible(&runtime, "home"));

    controller.push_route("/a").unwrap();
    draw(&mut runtime);
    draw(&mut runtime);
    assert_eq!(runtime.tree().element_with_key(&home_key), Some(home));
    assert!(!visible(&runtime, "home"));
    assert!(visible(&runtime, "next"));
    assert_eq!([home_builds.get(), next_builds.get()], [1, 1]);

    assert!(controller.dispatch_back());
    draw(&mut runtime);
    assert_eq!(runtime.tree().element_with_key(&home_key), Some(home));
    assert!(visible(&runtime, "home"));
    assert!(!visible(&runtime, "next"));
    assert!(runtime.tree().element_with_key(&"next".into()).is_none());
    assert_eq!([home_builds.get(), next_builds.get()], [1, 1]);
}

/// navigator_test.dart:3037
#[test]
fn initial_route_prefixes_are_mounted_offstage_and_reveal_the_same_elements() {
    let builds = [
        Rc::new(Cell::new(0)),
        Rc::new(Cell::new(0)),
        Rc::new(Cell::new(0)),
    ];
    let app = WidgetsApp::new(page("+/+", builds[0].clone()))
        .initial_route("/a/b")
        .on_generate_route({
            let builds = builds.clone();
            move |route| match route.location() {
                "/a" => Some(page("+/a+", builds[1].clone())),
                "/a/b" => Some(page("+/a/b+", builds[2].clone())),
                _ => None,
            }
        });
    let controller = app.controller();
    let mut runtime = Runtime::new(app.into()).unwrap();
    draw(&mut runtime);
    let keys = ["+/+", "+/a+", "+/a/b+"].map(Into::into);
    let ids = keys
        .clone()
        .map(|key| runtime.tree().element_with_key(&key));
    assert!(
        ids.iter().all(Option::is_some),
        "all initial pages are mounted: {ids:?}"
    );

    for top in (0..3).rev() {
        assert_eq!(
            ["+/+", "+/a+", "+/a/b+"].map(|label| visible(&runtime, label)),
            std::array::from_fn(|index| index == top)
        );
        assert_eq!(
            keys.clone()
                .map(|key| runtime.tree().element_with_key(&key)),
            std::array::from_fn(|index| if index <= top { ids[index] } else { None })
        );
        assert_eq!(builds.each_ref().map(|count| count.get()), [1, 1, 1]);
        if top != 0 {
            assert!(controller.dispatch_back());
            draw(&mut runtime);
        }
    }
}

#[test]
fn two_pushes_of_the_same_name_own_independent_mounted_pages() {
    let factory_calls = Rc::new(Cell::new(0));
    let calls = factory_calls.clone();
    let app = WidgetsApp::empty().route("/a", move || {
        let ordinal = calls.get();
        calls.set(ordinal + 1);
        let label = ["first /a", "second /a"][ordinal];
        Widget::from(Text::new(label)).with_key(label)
    });
    let controller = app.controller();
    let mut runtime = Runtime::new(app.into()).unwrap();
    draw(&mut runtime);

    controller.push_route("/a").unwrap();
    draw(&mut runtime);
    let first_key = "first /a".into();
    let first = runtime.tree().element_with_key(&first_key).unwrap();
    controller.push_route("/a").unwrap();
    draw(&mut runtime);
    assert_eq!(runtime.tree().element_with_key(&first_key), Some(first));
    assert!(!visible(&runtime, "first /a"));
    assert!(visible(&runtime, "second /a"));
    assert_eq!(factory_calls.get(), 2);

    assert!(controller.dispatch_back());
    draw(&mut runtime);
    assert_eq!(runtime.tree().element_with_key(&first_key), Some(first));
    assert!(visible(&runtime, "first /a"));
    assert!(!visible(&runtime, "second /a"));
    assert_eq!(
        factory_calls.get(),
        2,
        "back does not call the page factory"
    );
}
