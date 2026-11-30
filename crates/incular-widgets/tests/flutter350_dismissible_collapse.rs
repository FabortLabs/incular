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
