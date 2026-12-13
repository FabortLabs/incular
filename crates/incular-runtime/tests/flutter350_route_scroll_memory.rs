use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::{Constraints, TextDirection};
use incular_core::{Size, time::Instant};
use incular_navigation::{Navigator, PageRouteBuilder};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{
    Directionality, ListView, PageStorageKey, ScrollController, Stack, Text, Widget,
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

fn numbers(from: usize, controller: ScrollController) -> Widget {
    ListView::builder(50, move |index| {
        let number = from + index;
        Widget::from(Text::new(number.to_string())).with_key(row_key(number))
    })
    .item_extent(100.)
    .page_storage_key(PageStorageKey::new("ThePositiveNumbers"))
    .controller(controller)
    .into()
}

fn row_key(number: usize) -> incular_widgets::internal::Key {
    incular_widgets::internal::Key::from(format!("route-number-{number}").as_str())
}

fn visible(runtime: &Runtime, from: usize) -> Vec<usize> {
    let tree = runtime.tree();
    (from..from + 50)
        .filter(|&number| {
            tree.element_with_key(&row_key(number))
                .and_then(|element| tree.element_bounds(element))
                .is_some_and(|rect| {
                    rect.origin.y < VIEW.height && rect.origin.y + rect.size.height > 0.
                })
        })
        .collect()
}

/// Flutter scroll_position_test.dart:168. The native controllers belong
/// to each mounted viewport because they permit one metric writer each.
#[test]
fn a_returning_route_restores_the_exact_list_offset_with_and_without_maintained_state() {
    for maintain in [true, false] {
        let nav = Navigator::new();
        let home = ScrollController::new().with_initial_scroll_offset(110.);
        let next = ScrollController::new().with_initial_scroll_offset(110.);
        nav.push(
            PageRouteBuilder::new("/", numbers(0, home.clone()))
                .maintain_state(maintain)
                .build(),
        );

        let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
        let outlet = Rc::new(RefCell::new(RouteOutlet::new(
            &nav,
            &runtime.spawner().scope(),
        )));
        runtime
            .register_builder(runtime.tree().root().unwrap(), {
                let outlet = outlet.clone();
                move || {
                    Stack::new([Directionality::new(
                        TextDirection::Ltr,
                        outlet.borrow().widget(),
                    )])
                    .into()
                }
            })
            .unwrap();
        let base = Instant::now();
        let constraints = Constraints::tight(VIEW);
        runtime.run_frame_at(constraints, base).unwrap();
        RouteOutlet::attach(&outlet, &mut runtime).unwrap();
        let draw = |runtime: &mut Runtime, ms| {
            RouteOutlet::present_frame_at(
                &outlet,
                runtime,
                constraints,
                base + Duration::from_millis(ms),
            )
            .unwrap();
        };
        draw(&mut runtime, 16);
        assert_eq!(home.offset(), 110.);
        assert_eq!(visible(&runtime, 0), (1..=7).collect::<Vec<_>>());

        assert!(home.jump_to(1000.));
        draw(&mut runtime, 1016);
        assert_eq!(visible(&runtime, 0), (10..=15).collect::<Vec<_>>());
        let before = runtime.tree().element_with_key(&row_key(10)).unwrap();
        nav.push(
            PageRouteBuilder::new("/second", numbers(10_000, next.clone()))
                .maintain_state(maintain)
                .build(),
        );
        draw(&mut runtime, 1032);
        draw(&mut runtime, 2032);
        assert_eq!(next.offset(), 110.);
        assert_eq!(
            visible(&runtime, 10_000),
            (10_001..=10_007).collect::<Vec<_>>()
        );
        assert_eq!(home.has_clients(), maintain);

        assert!(next.jump_to(895.));
        draw(&mut runtime, 2040);
        assert!(nav.pop().is_some());
        draw(&mut runtime, 2048);
        assert_eq!(home.offset(), 1000., "maintainState={maintain}");
        draw(&mut runtime, 3048);
        assert_eq!(visible(&runtime, 0), (10..=15).collect::<Vec<_>>());
        let after = runtime.tree().element_with_key(&row_key(10)).unwrap();
        assert_eq!(before == after, maintain);

        // An identically named new route must not inherit the popped
        // route's state, even when it receives the same controller.
        nav.push(
            PageRouteBuilder::new("/second", numbers(10_000, next.clone()))
                .maintain_state(maintain)
                .build(),
        );
        draw(&mut runtime, 3064);
        draw(&mut runtime, 4064);
        assert_eq!(next.offset(), 110.);
        assert_eq!(
            visible(&runtime, 10_000),
            (10_001..=10_007).collect::<Vec<_>>()
        );
    }
}
