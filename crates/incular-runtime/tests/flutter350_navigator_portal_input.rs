use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use incular_config::Constraints;
use incular_core::{
    InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
    PointerSampleMetadata, Size, time::Instant,
};
use incular_navigation::{Navigator, PageRouteBuilder};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{
    Align, Alignment, Directionality, GestureDetector, HitTestBehavior, Listener, OverlayPortal,
    OverlayPortalController, SizedBox, Stack, TextDirection, TransientDismissPolicy,
    TransientPresentation, Widget,
};

fn contact(runtime: &mut Runtime, pointer: u64, phase: PointerPhase, position: Offset) {
    let _ = runtime.handle_input(InputEvent::PointerWithMetadata {
        pointer,
        device: 1,
        kind: PointerDeviceKind::Touch,
        buttons: if phase == PointerPhase::Down {
            PRIMARY_POINTER_BUTTON
        } else {
            0
        },
        button: Some(PRIMARY_POINTER_BUTTON),
        sample: PointerSampleMetadata::EMPTY,
        phase,
        position,
    });
}

fn tap(runtime: &mut Runtime, pointer: u64, position: Offset) {
    contact(runtime, pointer, PointerPhase::Down, position);
    contact(runtime, pointer, PointerPhase::Up, position);
}

fn point(runtime: &Runtime, key: &str) -> Offset {
    let tree = runtime.tree();
    let id = tree.element_with_key(&key.into()).unwrap();
    let bounds = tree.element_bounds(id).unwrap();
    bounds.origin + Offset::new(bounds.size.width / 2., bounds.size.height / 2.)
}

#[test]
fn a_view_space_popup_follows_its_departing_routes_pointer_fence() {
    let navigator = Navigator::new();
    let taps = Rc::new(Cell::new(0));
    let cancelled = Rc::new(Cell::new(0));
    let portal = OverlayPortalController::new();
    portal.show();
    let popup = Widget::from(
        Listener::new(
            GestureDetector::new(SizedBox::square(60.))
                .behavior(HitTestBehavior::Opaque)
                .on_tap({
                    let taps = taps.clone();
                    move || taps.set(taps.get() + 1)
                }),
        )
        .on_pointer_cancel({
            let cancelled = cancelled.clone();
            move |_| cancelled.set(cancelled.get() + 1)
        }),
    )
    .with_key("popup");
    let open_route = Widget::from(
        GestureDetector::new(SizedBox::square(60.))
            .behavior(HitTestBehavior::Opaque)
            .on_tap({
                let navigator = navigator.clone();
                move || {
                    navigator.replace(PageRouteBuilder::new("/second", SizedBox::expand()).build());
                }
            }),
    )
    .with_key("open second");
    let home = Directionality::new(
        TextDirection::Ltr,
        Align::new(
            Alignment::TOP_LEFT,
            OverlayPortal::new(open_route)
                .controller(portal)
                .presentation(TransientPresentation::Overlay)
                .anchor_point(Offset::new(140., 100.))
                .dismiss_policy(TransientDismissPolicy::tooltip())
                .overlay_child(popup),
        ),
    );
    navigator.push(PageRouteBuilder::new("/", home).build());

    let constraints = Constraints::tight(Size::new(450., 320.));
    let now = Instant::now();
    let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
    let outlet = Rc::new(RefCell::new(RouteOutlet::new(
        &navigator,
        &runtime.spawner().scope(),
    )));
    runtime
        .register_builder(runtime.tree().root().unwrap(), {
            let outlet = outlet.clone();
            move || Stack::new([outlet.borrow().widget()]).into()
        })
        .unwrap();
    runtime.run_frame_at(constraints, now).unwrap();
    RouteOutlet::attach(&outlet, &mut runtime).unwrap();
    let draw = |runtime: &mut Runtime, ms| {
        RouteOutlet::present_frame_at(
            &outlet,
            runtime,
            constraints,
            now + Duration::from_millis(ms),
        )
        .unwrap();
    };
    draw(&mut runtime, 1);
    let popup = point(&runtime, "popup");
    let open = point(&runtime, "open second");
    tap(&mut runtime, 1, popup);
    assert_eq!(
        taps.get(),
        1,
        "control: popup receives touches on the live route"
    );

    contact(&mut runtime, 2, PointerPhase::Down, popup);
    tap(&mut runtime, 3, open);
    assert_eq!(navigator.current().unwrap().name, "/second");
    assert_eq!(cancelled.get(), 1, "a held popup contact is cancelled");
    contact(&mut runtime, 2, PointerPhase::Up, popup);
    tap(&mut runtime, 4, popup);
    assert_eq!(taps.get(), 1, "new contacts cannot reach the stale popup");

    draw(&mut runtime, 2);
    assert!(runtime.tree().element_with_key(&"popup".into()).is_some());
    draw(&mut runtime, 152);
    tap(&mut runtime, 5, popup);
    assert_eq!(
        taps.get(),
        1,
        "the popup is still ignored while its route exits"
    );
    draw(&mut runtime, 303);
    assert!(runtime.tree().element_with_key(&"popup".into()).is_none());
}
