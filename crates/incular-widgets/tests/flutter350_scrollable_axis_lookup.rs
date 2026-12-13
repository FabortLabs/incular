//! Mounted axis-scoped lookups, subscriptions and deferred loading.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Instant,
};

use incular_config::{Axis, AxisDirection, Constraints, TextDirection};
use incular_core::Size;
use incular_scroll::{ScrollController, ScrollMetrics, ScrollPhysics};
use incular_widgets::{
    Builder, Column, DependencyEffect, Directionality, Scrollable, SingleChildScrollView, SizedBox,
    Widget, internal::WidgetTree,
};

fn frame(tree: &mut WidgetTree) {
    let now = Instant::now();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    tree.update_compositor(now).unwrap();
    tree.verify_invariants().unwrap();
}

fn content() -> Widget {
    SizedBox::new().width(1200.).height(1200.).into()
}

#[test]
fn an_axis_lookup_skips_the_nearer_orthogonal_view_and_uses_its_real_loading_policy() {
    let outer = ScrollController::new();
    let inner = ScrollController::new();
    let resolved = Rc::new(Cell::new(false));
    let horizontal_policy =
        ScrollPhysics::CLAMPING.with_deferred_loading_heuristic(|_, metrics: ScrollMetrics, _| {
            assert_eq!(metrics.axis, Axis::Horizontal);
            assert_eq!(metrics.axis_direction, AxisDirection::Right);
            true
        });
    let vertical_policy = ScrollPhysics::CLAMPING.with_deferred_loading_heuristic(|_, _, _| false);
    let probe = Builder::new({
        let (outer, inner, resolved) = (outer.clone(), inner.clone(), resolved.clone());
        move |context| {
            assert_eq!(Scrollable::of(context).controller(), &inner);
            let horizontal = Scrollable::of_axis(context, Axis::Horizontal);
            assert_eq!(horizontal.controller(), &outer);
            assert_eq!(horizontal.axis_direction(), AxisDirection::Right);
            assert!(Scrollable::recommend_deferred_loading_for_axis(
                context,
                Axis::Horizontal
            ));
            assert!(!Scrollable::recommend_deferred_loading_for_axis(
                context,
                Axis::Vertical
            ));
            resolved.set(true);
            content()
        }
    });
    // This direction only applies to the nested builder, not the outer
    // viewport that already resolved its physical horizontal direction.
    let nested = SingleChildScrollView::new(Directionality::new(TextDirection::Rtl, probe))
        .controller(inner)
        .physics(vertical_policy);
    let view = SingleChildScrollView::new(nested)
        .scroll_direction(Axis::Horizontal)
        .controller(outer)
        .physics(horizontal_policy);
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, view).into())
        .unwrap();
    frame(&mut tree);
    assert!(resolved.get());
}

#[test]
fn replacing_an_outer_controller_notifies_the_axis_subscriber_not_the_nearer_one() {
    let horizontal_resolves = Rc::new(RefCell::new(Vec::new()));
    let vertical_resolves = Rc::new(Cell::new(0));
    let near = ScrollController::new();
    let horizontal_dependent = DependencyEffect::new(content(), {
        let resolves = horizontal_resolves.clone();
        move |context| {
            resolves.borrow_mut().push(
                Scrollable::of_axis(context, Axis::Horizontal)
                    .controller()
                    .clone(),
            );
        }
    });
    let vertical_dependent = DependencyEffect::new(SizedBox::shrink(), {
        let resolves = vertical_resolves.clone();
        let near = near.clone();
        move |context| {
            assert_eq!(Scrollable::of(context).controller(), &near);
            resolves.set(resolves.get() + 1);
        }
    });
    let nested: Widget =
        SingleChildScrollView::new(Column::new([horizontal_dependent, vertical_dependent]))
            .controller(near)
            .into();
    let scene = |controller: Option<ScrollController>| {
        let mut outer =
            SingleChildScrollView::new(nested.clone()).scroll_direction(Axis::Horizontal);
        if let Some(controller) = controller {
            outer = outer.controller(controller);
        }
        Directionality::new(TextDirection::Ltr, outer).into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(None)).unwrap();
    frame(&mut tree);
    assert_eq!(vertical_resolves.get(), 1);
    assert_eq!(horizontal_resolves.borrow().len(), 1);
    let replacement = ScrollController::new();
    tree.update(root, scene(Some(replacement.clone()))).unwrap();
    frame(&mut tree);
    assert_eq!(vertical_resolves.get(), 1);
    let trace = horizontal_resolves.borrow();
    assert_eq!(trace.len(), 2);
    assert_ne!(trace[0], replacement);
    assert_eq!(trace[1], replacement);
}

#[test]
fn replacing_physics_notifies_the_position_dependency_without_resetting_pixels() {
    use incular_scroll::{ScrollNotificationSubscription, ScrollNotificationType};

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Step {
        Dependency(f32),
        Listener(f32),
    }

    let controller = ScrollController::new();
    let trace = Rc::new(RefCell::new(Vec::new()));
    let child = DependencyEffect::new(SizedBox::new().height(400.), {
        let trace = trace.clone();
        let subscription = RefCell::new(None::<ScrollNotificationSubscription>);
        move |context| {
            let position = Scrollable::of(context);
            let controller = position.controller();
            trace
                .borrow_mut()
                .push(Step::Dependency(controller.offset()));
            subscription.borrow_mut().replace(controller.add_listener({
                let trace = trace.clone();
                move |event| {
                    if event.kind == ScrollNotificationType::Update {
                        trace
                            .borrow_mut()
                            .push(Step::Listener(event.metrics.pixels));
                    }
                    false
                }
            }));
        }
    });
    let scene = |physics: Option<ScrollPhysics>| {
        let mut view = SingleChildScrollView::new(child.clone()).controller(controller.clone());
        if let Some(physics) = physics {
            view = view.physics(physics);
        }
        Directionality::new(TextDirection::Ltr, view).into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(None)).unwrap();
    frame(&mut tree);
    assert_eq!(trace.borrow().as_slice(), [Step::Dependency(0.)]);
    assert!(controller.jump_to(100.));
    assert_eq!(trace.borrow().last(), Some(&Step::Listener(100.)));
    tree.update(root, scene(Some(ScrollPhysics::CLAMPING)))
        .unwrap();
    frame(&mut tree);
    assert_eq!(trace.borrow().last(), Some(&Step::Dependency(100.)));

    assert!(controller.jump_to(200.));
    assert_eq!(trace.borrow().last(), Some(&Step::Listener(200.)));
    assert!(controller.jump_to(300.));
    assert_eq!(trace.borrow().last(), Some(&Step::Listener(300.)));
    tree.update(root, scene(Some(ScrollPhysics::BOUNCING)))
        .unwrap();
    frame(&mut tree);
    assert_eq!(trace.borrow().last(), Some(&Step::Dependency(300.)));
    assert!(controller.jump_to(400.));
    assert_eq!(trace.borrow().last(), Some(&Step::Listener(400.)));
    assert_eq!(
        trace
            .borrow()
            .iter()
            .filter(|step| matches!(step, Step::Dependency(_)))
            .count(),
        3
    );
}
