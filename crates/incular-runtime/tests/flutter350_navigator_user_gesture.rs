use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::Constraints;
use incular_core::{InputEvent, Offset, PointerPhase, Size, time::Instant};
use incular_navigation::{Navigator, PageRouteBuilder, Route, UserGestureEvent};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{Center, GestureDetector, HitTestBehavior, SizedBox, Stack, Widget};

/// navigator_test.dart:2285
#[test]
fn a_user_gesture_observer_reads_the_current_and_previous_mounted_routes() {
    let nav = Navigator::new();
    let observed = Rc::new(RefCell::new(Vec::new()));
    let observer = nav.observe_user_gesture({
        let observed = observed.clone();
        move |event| match event {
            UserGestureEvent::Started { route, previous } => {
                observed
                    .borrow_mut()
                    .push(Some((route.name, previous.map(|r| r.name))));
            }
            UserGestureEvent::Stopped => observed.borrow_mut().push(None),
        }
    });
    nav.push(Route::new(
        "/",
        Center::new(
            GestureDetector::new(SizedBox::square(80.))
                .behavior(HitTestBehavior::Opaque)
                .on_tap({
                    let nav = nav.clone();
                    move || {
                        nav.push(
                            PageRouteBuilder::new(
                                "/A",
                                Widget::from(SizedBox::expand()).with_key("page A"),
                            )
                            .build(),
                        );
                    }
                }),
        ),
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
    let bounds = Constraints::tight(Size::new(320., 240.));
    let start = Instant::now();
    runtime.run_frame_at(bounds, start).unwrap();
    RouteOutlet::attach(&outlet, &mut runtime).unwrap();
    RouteOutlet::present_frame_at(
        &outlet,
        &mut runtime,
        bounds,
        start + Duration::from_millis(1),
    )
    .unwrap();

    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let _ = runtime.handle_input(InputEvent::Pointer {
            phase,
            position: Offset::new(160., 120.),
        });
    }
    for ms in [2, 1002] {
        RouteOutlet::present_frame_at(
            &outlet,
            &mut runtime,
            bounds,
            start + Duration::from_millis(ms),
        )
        .unwrap();
    }
    assert!(runtime.tree().element_with_key(&"page A".into()).is_some());
    assert_eq!(nav.current().unwrap().name, "/A");
    assert!(observed.borrow().is_empty());

    nav.did_start_user_gesture();
    assert!(nav.user_gesture_in_progress());
    assert_eq!(
        *observed.borrow(),
        [Some(("/A".to_owned(), Some("/".to_owned())))]
    );
    nav.did_start_user_gesture();
    nav.did_stop_user_gesture();
    assert_eq!(observed.borrow().len(), 1);
    assert!(nav.user_gesture_in_progress());
    nav.did_stop_user_gesture();
    assert_eq!(observed.borrow().last(), Some(&None));
    assert!(!nav.user_gesture_in_progress());
    drop(observer);
    nav.did_start_user_gesture();
    nav.did_stop_user_gesture();
    assert_eq!(observed.borrow().len(), 2);
}

#[test]
fn a_user_gesture_owned_by_local_history_does_not_announce_a_previous_route() {
    use incular_navigation::LocalHistoryEntry;

    let nav = Navigator::new();
    nav.push(Route::new("/", SizedBox::expand()));
    let detail = nav.push(Route::new("/detail", SizedBox::expand()));
    let observed = Rc::new(RefCell::new(Vec::new()));
    let _observer = nav.observe_user_gesture({
        let observed = observed.clone();
        move |event| {
            if let UserGestureEvent::Started { route, previous } = event {
                observed
                    .borrow_mut()
                    .push((route.id, previous.map(|route| route.id)));
            }
        }
    });
    assert!(nav.add_local_history_entry(detail, LocalHistoryEntry::new(|| {})));
    nav.did_start_user_gesture();
    assert_eq!(*observed.borrow(), [(detail, None)]);
    assert_eq!(nav.current().unwrap().id, detail);
    nav.did_stop_user_gesture();
    assert!(!nav.user_gesture_in_progress());
}
