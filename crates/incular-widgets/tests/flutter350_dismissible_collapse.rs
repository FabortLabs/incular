//! Dismissible retains the selected background while the row shrinks.

use std::time::{Duration, Instant};

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, DragStartBehavior, Offset, PointerPhase, Size};
use incular_gestures::PointerEvent;
use incular_widgets::{
    Directionality, DismissDirection, Dismissible, Widget,
    internal::{Key, WidgetTree},
};

fn exercise_collapse(direction: DismissDirection, delta: Offset, background: &str) {
    let square = Size::new(100., 100.);
    let constraints = Constraints::loose(square);
    let card = Widget::box_(square, Color::WHITE).with_key(Key::from("foreground"));
    let primary = Widget::box_(square, Color::BLACK).with_key(Key::from("primary"));
    let secondary = Widget::box_(square, Color::BLACK).with_key(Key::from("secondary"));
    let row = Widget::from(
        Dismissible::new(direction, card, |_| {})
            .background(primary)
            .secondary_background(secondary)
            .drag_start_behavior(DragStartBehavior::Down),
    )
    .with_key(Key::from("row"));
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, row).into())
        .unwrap();
    tree.layout(constraints).unwrap();
    let base = Instant::now();
    let start = Offset::new(50. - delta.x * 0.499, 50. - delta.y * 0.499);
    for (millis, phase, position) in [
        (0, PointerPhase::Down, start),
        (50, PointerPhase::Move, start + delta),
        (100, PointerPhase::Up, start + delta),
    ] {
        tree.dispatch_gesture(PointerEvent {
            pointer: 1,
            position,
            phase,
            time: base + Duration::from_millis(millis),
        });
    }

    for millis in [120, 220, 300] {
        tree.update_compositor(base + Duration::from_millis(millis))
            .unwrap();
        tree.layout(constraints).unwrap();
        assert!(
            tree.element_with_key(&Key::from("foreground")).is_none(),
            "the sliding child has already left"
        );
        let background = tree
            .element_with_key(&Key::from(background))
            .expect("the exposed dismiss direction's background must stay mounted during collapse");
        assert_eq!(tree.element_bounds(background).unwrap().size, square);
    }
    let opposite = if background == "primary" {
        "secondary"
    } else {
        "primary"
    };
    assert!(tree.element_with_key(&Key::from(opposite)).is_none());
    let row = tree.element_with_key(&Key::from("row")).unwrap();
    let bounds = tree.element_bounds(row).unwrap().size;
    // The child keeps its prior size; only its available paint area shrinks.
    if delta.x != 0. {
        assert_eq!(bounds.width, 100.);
        assert!((0.0..100.0).contains(&bounds.height), "{bounds:?}");
    } else {
        assert_eq!(bounds.height, 100.);
        assert!((0.0..100.0).contains(&bounds.width), "{bounds:?}");
    }
}

#[test]
fn collapse_starts_with_a_full_sized_background_and_clips_the_shrinking_axis() {
    exercise_collapse(
        DismissDirection::Horizontal,
        Offset::new(100., 0.),
        "primary",
    );
}

#[test]
fn collapse_keeps_the_secondary_background_for_swipes_left_or_up() {
    exercise_collapse(
        DismissDirection::Horizontal,
        Offset::new(-100., 0.),
        "secondary",
    );
    exercise_collapse(
        DismissDirection::Vertical,
        Offset::new(0., -100.),
        "secondary",
    );
}

fn swipe_right_past_edge(tree: &mut WidgetTree, name: &str, base: Instant, millis: u64) {
    let id = tree.element_with_key(&Key::from(name)).unwrap();
    let bounds = tree.element_bounds(id).unwrap();
    let start = bounds.origin + Offset::new(0.1, bounds.size.height * 0.5);
    let end = start + Offset::new(bounds.size.width, 0.);
    for (step, phase, position) in [
        (0, PointerPhase::Down, start),
        (10, PointerPhase::Move, end),
        (20, PointerPhase::Up, end),
    ] {
        tree.dispatch_gesture(PointerEvent {
            pointer: 1,
            position,
            phase,
            time: base + Duration::from_millis(millis + step),
        });
    }
}

fn pump(tree: &mut WidgetTree, base: Instant, millis: u64, constraints: Constraints) {
    tree.update_compositor(base + Duration::from_millis(millis))
        .unwrap();
    tree.layout(constraints).unwrap();
}

#[test]
fn the_bottom_foreground_then_the_top_foreground_can_slide_out_in_one_column() {
    use incular_widgets::{Column, SizedBox};

    let scene = Widget::from(Column::new(["top", "bottom"].map(|id| {
        let body = Widget::box_(Size::new(100., 100.), Color::WHITE).with_key(Key::from(id));
        Widget::from(
            Dismissible::new(DismissDirection::Horizontal, body, |_| {})
                .drag_start_behavior(DragStartBehavior::Down),
        )
    })));
    let widget: Widget = Directionality::new(
        TextDirection::Ltr,
        SizedBox::new().width(100.).height(1000.).child(scene),
    )
    .into();
    let mut tree = WidgetTree::new();
    tree.mount(widget).unwrap();
    let constraints = Constraints::loose(Size::new(800., 600.));
    let base = Instant::now();
    pump(&mut tree, base, 0, constraints);
    for name in ["top", "bottom"] {
        assert!(tree.element_with_key(&Key::from(name)).is_some());
    }

    swipe_right_past_edge(&mut tree, "bottom", base, 30);
    pump(&mut tree, base, 50, constraints);
    pump(&mut tree, base, 1050, constraints);
    assert!(tree.element_with_key(&Key::from("bottom")).is_none());
    assert!(tree.element_with_key(&Key::from("top")).is_some());

    swipe_right_past_edge(&mut tree, "top", base, 1080);
    pump(&mut tree, base, 1100, constraints);
    pump(&mut tree, base, 2100, constraints);
    assert!(tree.element_with_key(&Key::from("bottom")).is_none());
    assert!(tree.element_with_key(&Key::from("top")).is_none());
}

#[cfg(debug_assertions)]
#[test]
fn a_rebuild_that_keeps_the_dismissed_row_reports_the_removal_contract() {
    use incular_core::FlutterError;
    use incular_widgets::ListView;
    use std::{cell::Cell, rc::Rc};

    let dismissed = Rc::new(Cell::new(0));
    let view = || {
        let callbacks = dismissed.clone();
        let child = Widget::box_(Size::new(100., 100.), Color::WHITE).with_key(Key::from("label"));
        let item = Widget::from(
            Dismissible::new(DismissDirection::Horizontal, child, move |direction| {
                assert_eq!(direction, DismissDirection::StartToEnd);
                callbacks.set(callbacks.get() + 1);
            })
            .drag_start_behavior(DragStartBehavior::Down),
        )
        .with_key(Key::from(1_u64));
        Widget::from(Directionality::new(
            TextDirection::Ltr,
            ListView::new([item]).item_extent(100.),
        ))
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(view()).unwrap();
    let constraints = Constraints::tight(Size::new(200., 200.));
    let base = Instant::now();
    pump(&mut tree, base, 0, constraints);
    swipe_right_past_edge(&mut tree, "label", base, 30);
    for millis in [51, 75, 399, 500] {
        pump(&mut tree, base, millis, constraints);
    }
    assert_eq!(dismissed.get(), 1);
    assert!(tree.element_with_key(&Key::from("label")).is_none());
    // Flutter reports the violation through FlutterError while building the
    // row; the test framework's takeException sees it.
    let reports = Rc::new(std::cell::RefCell::new(Vec::new()));
    FlutterError::with_error_handler(
        {
            let reports = reports.clone();
            move |details| {
                let text = details.to_string();
                reports
                    .borrow_mut()
                    .push(text.split_whitespace().collect::<Vec<_>>().join(" "));
            }
        },
        || {
            tree.update(root, view()).unwrap();
            tree.layout(constraints).unwrap();
        },
    );
    let reports = reports.borrow();
    let message = reports
        .iter()
        .find(|report| report.contains("A dismissed Dismissible widget is still part of the tree."))
        .unwrap_or_else(|| panic!("retaining the dismissed row should report: {reports:?}"));
    assert!(
        message.contains("immediately remove the Dismissible"),
        "{message}"
    );
}
