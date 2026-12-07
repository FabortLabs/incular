use incular_config::{Axis, Constraints, EdgeInsets, TextDirection};
use incular_core::{Color, Offset, Size};
use incular_widgets::internal::{Placeholder, SplitView, WidgetTree};
use incular_widgets::{
    ColoredBox, FittedBox, NavigationToolbar, OverflowBar, Padding, SizedBox, Text, Visibility,
    Widget,
};

#[test]
fn sized_box_builder_defaults_match_new() {
    assert_eq!(SizedBox::builder().build(), SizedBox::new());
}

#[test]
fn optional_child_builders_accept_widgets() {
    let child: Widget = Text::new("child").into();
    let sized_box = SizedBox::builder().child(child.clone()).build();
    assert_eq!(Widget::from(sized_box).debug_type_name(), "SizedBox");

    let colored_box = ColoredBox::builder()
        .color(Color::BLACK)
        .child(child.clone())
        .build();
    let lowered = Widget::from(colored_box);
    assert_eq!(lowered.debug_type_name(), "ColoredBox");
}

#[test]
fn overflow_bar_builder_preserves_child_order_and_switches_axes() {
    let child = |key| Widget::from(SizedBox::from_size(Size::new(20., 10.))).with_key(key);
    let overflow_bar = OverflowBar::builder()
        .children([child("first"), child("second")])
        .spacing(4.0)
        .overflow_spacing(6.0)
        .text_direction(TextDirection::Ltr)
        .build();
    let mut tree = WidgetTree::new();
    let widget = Widget::from(overflow_bar);
    assert_eq!(widget.debug_type_name(), "OverflowBar");
    tree.mount(widget).unwrap();
    let first = tree.element_with_key(&"first".into()).unwrap();
    let second = tree.element_with_key(&"second".into()).unwrap();

    tree.layout(Constraints::at_most(100., 100.)).unwrap();
    assert_eq!(tree.element_bounds(first).unwrap().origin, Offset::ZERO);
    assert_eq!(
        tree.element_bounds(second).unwrap().origin,
        Offset::new(24., 0.)
    );

    tree.layout(Constraints::at_most(30., 100.)).unwrap();
    assert_eq!(tree.element_bounds(first).unwrap().origin, Offset::ZERO);
    assert_eq!(
        tree.element_bounds(second).unwrap().origin,
        Offset::new(0., 16.)
    );
}

#[test]
fn required_child_builder_preserves_existing_lowering() {
    let child: Widget = Text::new("child").into();
    let padding = Padding::builder()
        .padding(EdgeInsets::all(4.0))
        .child(child.clone())
        .build();

    assert_eq!(
        Widget::from(padding),
        Widget::from(Padding::new(EdgeInsets::all(4.0), child,))
    );
}

#[test]
fn builder_defaults_match_constructor_defaults() {
    let child: Widget = Text::new("child").into();

    let fitted = FittedBox::builder().child(child.clone()).build();
    let fitted_from_constructor = FittedBox::new(child.clone());
    assert_eq!(fitted, fitted_from_constructor);

    let visibility = Visibility::builder().child(child.clone()).build();
    let visibility_from_constructor = Visibility::new(child);
    assert_eq!(visibility, visibility_from_constructor);

    let placeholder = Placeholder::builder().build();
    assert_eq!(placeholder, Placeholder::new());

    let toolbar = NavigationToolbar::builder().build();
    assert_eq!(toolbar, NavigationToolbar::new());
}

#[test]
fn split_view_builder_keeps_callback_private_and_children_generic() {
    let child: Widget = Text::new("child").into();
    let split = SplitView::builder()
        .axis(Axis::Horizontal)
        .first(child.clone())
        .second(child)
        .build();

    assert_eq!(Widget::from(split).debug_type_name(), "Row");
}

#[test]
fn split_divider_guard_lives_through_rebuild_and_drops_on_cancel_or_unmount() {
    use std::{cell::RefCell, rc::Rc};

    use incular_core::{PRIMARY_POINTER_BUTTON, PointerPhase, time::Instant};
    use incular_widgets::{
        Directionality,
        internal::{PointerDeviceKind, RawPointerEvent},
    };

    struct Guard(Rc<RefCell<Vec<&'static str>>>);
    impl Drop for Guard {
        fn drop(&mut self) {
            self.0.borrow_mut().push("release");
        }
    }

    let events = Rc::new(RefCell::new(Vec::new()));
    let document: Widget = Directionality::new(
        TextDirection::Ltr,
        SplitView::horizontal(SizedBox::expand(), SizedBox::expand()).divider_drag_guard({
            let events = events.clone();
            move || {
                events.borrow_mut().push("acquire");
                Guard(events.clone())
            }
        }),
    )
    .into();
    let mut tree = WidgetTree::new();
    let root = tree.mount(document.clone()).unwrap();
    let c = Constraints::tight(Size::new(200., 100.));
    tree.layout(c).unwrap();
    let _ = tree.paint();
    let dispatch = |tree: &mut WidgetTree, id, phase, x| {
        let buttons = if phase == PointerPhase::Down || phase == PointerPhase::Move {
            PRIMARY_POINTER_BUTTON
        } else {
            0
        };
        let button = (phase == PointerPhase::Down || phase == PointerPhase::Up)
            .then_some(PRIMARY_POINTER_BUTTON);
        let position = Offset::new(x, 40.);
        let event = RawPointerEvent::new(
            0,
            id,
            PointerDeviceKind::Mouse,
            buttons,
            position,
            phase,
            Instant::now(),
        )
        .with_button(button);
        let hit = tree.pointer_hit_test(position);
        let _ = tree.dispatch_raw_pointer_with_hit(1, event, &hit);
        let _ = tree.dispatch_pointer_gesture_raw_with_hit(1, event, &hit);
        tree.settle_uncontested_raw_arena(1, event);
    };
    dispatch(&mut tree, 1, PointerPhase::Down, 40.);
    dispatch(&mut tree, 1, PointerPhase::Up, 40.);
    assert!(events.borrow().is_empty());
    dispatch(&mut tree, 2, PointerPhase::Down, 100.);
    assert_eq!(events.borrow().as_slice(), ["acquire"]);
    tree.update(root, document.clone()).unwrap();
    tree.layout(c).unwrap();
    let _ = tree.paint();
    assert_eq!(events.borrow().as_slice(), ["acquire"]);
    dispatch(&mut tree, 2, PointerPhase::Move, 145.);
    dispatch(&mut tree, 2, PointerPhase::Cancel, 145.);
    assert_eq!(events.borrow().as_slice(), ["acquire", "release"]);
    dispatch(&mut tree, 3, PointerPhase::Down, 100.);
    assert_eq!(
        events.borrow().as_slice(),
        ["acquire", "release", "acquire"]
    );
    tree.mount(SizedBox::shrink().into()).unwrap();
    assert_eq!(
        events.borrow().as_slice(),
        ["acquire", "release", "acquire", "release"]
    );
    drop(document);
}
