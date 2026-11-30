//! Pinned mounted counterparts to scroll_view_test.dart's layout and motion controls.
use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::{Constraints, TextDirection};
use incular_core::{
    DragStartBehavior, Offset, PointerDeviceKind, PointerPhase, Size, time::Instant,
};
use incular_gestures::PointerEvent;
use incular_scroll::ScrollController;
use incular_widgets::{
    CustomScrollView, Directionality, GestureDetector, HitTestBehavior, ListView, SizedBox, Sliver,
    SliverChildListDelegate, SliverList, Text, Widget,
    internal::{Key, WidgetTree},
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

fn frame(tree: &mut WidgetTree, now: Instant) {
    tree.layout(Constraints::tight(VIEW)).unwrap();
    tree.update_compositor(now).unwrap();
    let _ = tree.paint();
}

fn send(tree: &mut WidgetTree, time: Instant, pointer: u64, phase: PointerPhase, position: Offset) {
    tree.dispatch_pointer_gesture_in_window(
        0,
        1,
        PointerDeviceKind::Touch,
        PointerEvent {
            pointer,
            position,
            phase,
            time,
        },
    );
}

#[test]
fn a_shrunk_list_settles_a_fling_against_the_revised_boundary() {
    let controller = ScrollController::new();
    let scene = |count: usize| -> Widget {
        Directionality::new(
            TextDirection::Ltr,
            ListView::new(
                (0..count)
                    .map(|i| {
                        Widget::from(SizedBox::new().height(200.).child(Text::new(i.to_string())))
                    })
                    .collect::<Vec<_>>(),
            )
            .controller(controller.clone())
            .drag_start_behavior(DragStartBehavior::Down),
        )
        .into()
    };

    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(30)).unwrap();
    let now = Instant::now();
    frame(&mut tree, now);
    // Flutter tester.flingFrom(-4000 px at 4000 px/s) uses 50 nonzero
    // moves, 20 ms between samples, and a frame after each dispatch.
    send(
        &mut tree,
        now,
        1,
        PointerPhase::Down,
        Offset::new(400., 300.),
    );
    for step in 0..=50 {
        send(
            &mut tree,
            now + Duration::from_millis(20 * step),
            1,
            PointerPhase::Move,
            Offset::new(400., 300. - 80. * step as f32),
        );
        frame(&mut tree, now + Duration::from_millis(20 * (step + 1)));
    }
    let release = now + Duration::from_millis(1020);
    send(
        &mut tree,
        release,
        1,
        PointerPhase::Up,
        Offset::new(400., -3700.),
    );
    assert_eq!(controller.offset(), 4000.);
    assert_eq!(controller.max_offset(), 5400.);
    assert!(
        controller.is_scrolling(),
        "release transferred to ballistic motion"
    );

    tree.update(root, scene(15)).unwrap();
    frame(&mut tree, release);
    for tick in 1..=4 {
        frame(&mut tree, release + Duration::from_millis(tick * 10));
    }
    for tick in 0..300 {
        if !tree.pump_scroll_flings(release + Duration::from_millis(40 + tick * 16), false) {
            break;
        }
        assert_ne!(tick, 299, "new geometry stopped the expired fling");
    }
    assert_eq!(controller.max_offset(), 2400.);
    assert_eq!(controller.offset(), 2400.);
}

#[test]
fn a_large_custom_scroll_drag_moves_paint_and_taps_to_the_new_row() {
    verify_large_drag_and_tap(true);
}

#[test]
fn a_large_list_view_drag_moves_paint_and_taps_to_the_new_row() {
    verify_large_drag_and_tap(false);
}

fn verify_large_drag_and_tap(custom: bool) {
    let controller = ScrollController::new();
    let tapped = Rc::new(RefCell::new(Vec::new()));
    let children = (0..50)
        .map(|i| {
            let tapped = tapped.clone();
            let label = match i {
                0 => "Alabama",
                20 => "Massachusetts",
                27 => "Nevada",
                _ => "",
            };
            Widget::from(
                GestureDetector::new(SizedBox::new().height(200.).child(Text::new(label)))
                    .behavior(HitTestBehavior::Opaque)
                    .on_tap(move || tapped.borrow_mut().push(i)),
            )
            .with_key(i as u64)
        })
        .collect::<Vec<_>>();
    let view = if custom {
        let list = SliverList::delegate(SliverChildListDelegate::new(children));
        Widget::from(
            CustomScrollView::new([Box::new(list) as Box<dyn Sliver>])
                .controller(controller.clone())
                .drag_start_behavior(DragStartBehavior::Down),
        )
    } else {
        Widget::from(
            ListView::new(children)
                .controller(controller.clone())
                .drag_start_behavior(DragStartBehavior::Down),
        )
    };

    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, view).into())
        .unwrap();
    let now = Instant::now();
    frame(&mut tree, now);
    let tap = |tree: &mut WidgetTree, pointer, millis: u64| {
        for (phase, dt) in [(PointerPhase::Down, 0), (PointerPhase::Up, 20)] {
            send(
                tree,
                now + Duration::from_millis(millis + dt),
                pointer,
                phase,
                Offset::new(400., 100.),
            );
        }
    };
    tap(&mut tree, 1, 10);
    assert_eq!(*tapped.borrow(), [0]);
    assert!(tree.element_with_key(&Key::Value(27)).is_none());

    send(
        &mut tree,
        now + Duration::from_millis(70),
        2,
        PointerPhase::Down,
        Offset::new(400., 100.),
    );
    send(
        &mut tree,
        now + Duration::from_millis(90),
        2,
        PointerPhase::Move,
        Offset::new(400., -3900.),
    );
    frame(&mut tree, now + Duration::from_millis(90));
    send(
        &mut tree,
        now + Duration::from_millis(1090),
        2,
        PointerPhase::Up,
        Offset::new(400., -3900.),
    );
    frame(&mut tree, now + Duration::from_millis(1100));
    assert_eq!(controller.offset(), 4000.);
    assert!(tree.element_with_key(&Key::Value(0)).is_none());
    let row = tree
        .element_with_key(&Key::Value(20))
        .expect("Massachusetts is visible");
    let rect = tree.element_bounds(row).unwrap();
    assert_eq!(
        rect.origin + Offset::new(rect.size.width * 0.5, rect.size.height * 0.5),
        Offset::new(400., 100.)
    );

    tap(&mut tree, 3, 1120);
    assert_eq!(*tapped.borrow(), [0, 20]);
}
