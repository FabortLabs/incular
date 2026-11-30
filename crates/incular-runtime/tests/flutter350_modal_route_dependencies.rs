use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::Constraints;
use incular_core::{Size, time::Instant};
use incular_navigation::{ModalRoute, Navigator, PageRouteBuilder, Route, RouteSettings};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{Builder, SizedBox, Stack, Widget};

#[derive(Clone, Copy)]
enum Aspect {
    Current,
    CanPop,
}

fn page(name: &'static str, aspect: Aspect, observed: &Rc<RefCell<Vec<String>>>) -> Route {
    let observed = observed.clone();
    PageRouteBuilder::new(
        name,
        Builder::new(move |context| {
            let settings = ModalRoute::settings_of(context).expect("mounted page settings");
            let (aspect, value) = match aspect {
                Aspect::Current => ("isCurrent", ModalRoute::is_current_of(context).unwrap()),
                Aspect::CanPop => ("canPop", ModalRoute::can_pop_of(context).unwrap()),
            };
            observed
                .borrow_mut()
                .push(format!("building {} - {aspect}: {value}", settings.name()));
            SizedBox::expand().into()
        }),
    )
    .settings(RouteSettings::new(name))
    .build()
}

/// navigator_test.dart:2463
#[test]
fn builders_rebuild_only_for_the_modal_route_aspects_they_read() {
    let nav = Navigator::new();
    let log = Rc::new(RefCell::new(Vec::new()));
    nav.push(page("page 1", Aspect::CanPop, &log));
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
    let constraints = Constraints::tight(Size::new(320., 240.));
    let now = Instant::now();
    runtime.run_frame_at(constraints, now).unwrap();
    RouteOutlet::attach(&outlet, &mut runtime).unwrap();
    let draw = |runtime: &mut Runtime| {
        RouteOutlet::present_frame_at(
            &outlet,
            runtime,
            constraints,
            now + Duration::from_millis(1),
        )
        .unwrap();
    };
    draw(&mut runtime);
    let mut expected = vec!["building page 1 - canPop: false"];
    assert_eq!(*log.borrow(), expected);

    nav.push(page("page 2", Aspect::Current, &log));
    assert_eq!(*log.borrow(), expected);
    draw(&mut runtime);
    expected.push("building page 2 - isCurrent: true");
    assert_eq!(*log.borrow(), expected);

    nav.push(page("page 3", Aspect::CanPop, &log));
    assert_eq!(*log.borrow(), expected);
    draw(&mut runtime);
    expected.extend([
        "building page 3 - canPop: true",
        "building page 2 - isCurrent: false",
    ]);
    assert_eq!(*log.borrow(), expected);

    nav.pop().unwrap();
    draw(&mut runtime);
    expected.push("building page 2 - isCurrent: true");
    assert_eq!(*log.borrow(), expected);

    nav.pop().unwrap();
    draw(&mut runtime);
    assert_eq!(*log.borrow(), expected);
}

/// navigator_test.dart:2325
#[test]
fn replacing_a_covered_route_builds_it_without_invalidating_unchanged_settings() {
    use incular_core::{InputEvent, Offset, PointerPhase};
    use incular_navigation::RouteId;
    use incular_widgets::{Center, GestureDetector, HitTestBehavior};
    use std::cell::Cell;

    fn target(on_tap: impl Fn() + 'static) -> Widget {
        Center::new(
            GestureDetector::new(SizedBox::square(80.))
                .behavior(HitTestBehavior::Opaque)
                .on_tap(on_tap),
        )
        .into()
    }

    let log = Rc::new(RefCell::new(Vec::new()));
    let b_id = Rc::new(Cell::new(None::<RouteId>));
    let nav = Navigator::new();
    nav.push(Route::new(
        "/",
        target({
            let (nav, log, b_id) = (nav.clone(), log.clone(), b_id.clone());
            move || {
                let body = Builder::new({
                    let (nav, log, b_id) = (nav.clone(), log.clone(), b_id.clone());
                    move |_| {
                        log.borrow_mut().push("building B".to_owned());
                        target({
                            let (nav, log, b_id) = (nav.clone(), log.clone(), b_id.clone());
                            move || {
                                nav.push(Route::new(
                                    "C",
                                    Builder::new({
                                        let (nav, log, b_id) =
                                            (nav.clone(), log.clone(), b_id.clone());
                                        move |context| {
                                            log.borrow_mut().push("building C".to_owned());
                                            let settings =
                                                ModalRoute::settings_of(context).unwrap();
                                            log.borrow_mut()
                                                .push(format!("found {}", settings.name()));
                                            target({
                                                let (nav, log, b_id) =
                                                    (nav.clone(), log.clone(), b_id.clone());
                                                move || {
                                                    let d = Route::new(
                                                        "D",
                                                        Builder::new({
                                                            let log = log.clone();
                                                            move |_| {
                                                                log.borrow_mut()
                                                                    .push("building D".to_owned());
                                                                SizedBox::expand().into()
                                                            }
                                                        }),
                                                    );
                                                    assert!(
                                                        nav.replace_route(b_id.get().unwrap(), d)
                                                            .is_some()
                                                    );
                                                }
                                            })
                                        }
                                    }),
                                ));
                            }
                        })
                    }
                });
                b_id.set(Some(nav.push(Route::new("B", body))));
            }
        }),
    ));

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
    let constraints = Constraints::tight(Size::new(320., 240.));
    runtime.run_frame(constraints).unwrap();
    RouteOutlet::attach(&outlet, &mut runtime).unwrap();
    let draw = |runtime: &mut Runtime| {
        RouteOutlet::present_frame(&outlet, runtime, constraints).unwrap();
    };
    let tap = |runtime: &mut Runtime| {
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let _ = runtime.handle_input(InputEvent::Pointer {
                phase,
                position: Offset::new(160., 120.),
            });
        }
    };
    draw(&mut runtime);
    assert!(log.borrow().is_empty());
    tap(&mut runtime);
    draw(&mut runtime);
    assert_eq!(*log.borrow(), ["building B"]);
    tap(&mut runtime);
    draw(&mut runtime);
    assert_eq!(*log.borrow(), ["building B", "building C", "found C"]);
    tap(&mut runtime);
    draw(&mut runtime);
    assert_eq!(
        *log.borrow(),
        ["building B", "building C", "found C", "building D"]
    );
    nav.pop().unwrap();
    draw(&mut runtime);
    assert_eq!(
        *log.borrow(),
        ["building B", "building C", "found C", "building D"]
    );
    assert_eq!(nav.current().unwrap().name, "D");
}

fn mount_route_scene(nav: &Navigator) -> (Runtime, Rc<RefCell<RouteOutlet>>) {
    let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
    let outlet = Rc::new(RefCell::new(RouteOutlet::new(
        nav,
        &runtime.spawner().scope(),
    )));
    runtime
        .register_builder(runtime.tree().root().unwrap(), {
            let outlet = outlet.clone();
            move || Stack::new([outlet.borrow().widget()]).into()
        })
        .unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(320., 240.)))
        .unwrap();
    RouteOutlet::attach(&outlet, &mut runtime).unwrap();
    (runtime, outlet)
}

fn draw_route_scene(runtime: &mut Runtime, outlet: &Rc<RefCell<RouteOutlet>>) {
    RouteOutlet::present_frame(outlet, runtime, Constraints::tight(Size::new(320., 240.))).unwrap();
}

#[test]
fn local_history_changes_the_root_can_pop_aspect_without_remounting_it() {
    use incular_navigation::LocalHistoryEntry;

    let nav = Navigator::new();
    let log = Rc::new(RefCell::new(Vec::new()));
    let home = nav.push(page("home", Aspect::CanPop, &log));
    let (mut runtime, outlet) = mount_route_scene(&nav);
    draw_route_scene(&mut runtime, &outlet);
    assert_eq!(*log.borrow(), ["building home - canPop: false"]);

    let entry = LocalHistoryEntry::new(|| {});
    assert!(nav.add_local_history_entry(home, entry.clone()));
    draw_route_scene(&mut runtime, &outlet);
    assert_eq!(
        *log.borrow(),
        [
            "building home - canPop: false",
            "building home - canPop: true"
        ]
    );

    assert!(entry.remove());
    draw_route_scene(&mut runtime, &outlet);
    assert_eq!(
        *log.borrow(),
        [
            "building home - canPop: false",
            "building home - canPop: true",
            "building home - canPop: false",
        ]
    );
    assert_eq!(nav.current().unwrap().id, home);
}

#[test]
fn a_same_key_rename_only_rebuilds_the_settings_dependent_builder() {
    use incular_navigation::{Page, PageKey};
    use incular_widgets::Column;

    let name_log = Rc::new(RefCell::new(Vec::new()));
    let current_log = Rc::new(RefCell::new(Vec::new()));
    let body = Widget::from(Column::new([
        Builder::new({
            let log = name_log.clone();
            move |context| {
                log.borrow_mut()
                    .push(ModalRoute::settings_of(context).unwrap().name().to_owned());
                SizedBox::square(8.).into()
            }
        }),
        Builder::new({
            let log = current_log.clone();
            move |context| {
                log.borrow_mut()
                    .push(ModalRoute::is_current_of(context).unwrap());
                SizedBox::square(8.).into()
            }
        }),
    ]))
    .with_key("fixed page content");
    let retaining_key = PageKey::new("same page").unwrap();
    let nav = Navigator::new();
    let select = |name| {
        nav.set_pages([Page::new(name, body.clone()).key(retaining_key.clone())])
            .unwrap()
    };
    select("before");
    let (mut runtime, outlet) = mount_route_scene(&nav);
    draw_route_scene(&mut runtime, &outlet);
    let id = nav.current().unwrap().id;
    let content_key = "fixed page content".into();
    let mounted = runtime.tree().element_with_key(&content_key).unwrap();
    assert_eq!(*name_log.borrow(), ["before"]);
    assert_eq!(*current_log.borrow(), [true]);

    select("after");
    draw_route_scene(&mut runtime, &outlet);
    assert_eq!(nav.current().unwrap().id, id);
    assert_eq!(runtime.tree().element_with_key(&content_key), Some(mounted));
    assert_eq!(*name_log.borrow(), ["before", "after"]);
    assert_eq!(*current_log.borrow(), [true]);
}
