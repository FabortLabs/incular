use incular_config::TextDirection;
use incular_widgets::{RotatedBox, Row, SizedBox, Text, Widget, internal::WidgetTree};

#[test]
fn quarter_turns_swap_all_intrinsics_before_layout_and_refresh_the_retained_cache() {
    let fixture = |turns| {
        Widget::from(RotatedBox::new(
            turns,
            SizedBox::new().width(30.).height(70.),
        ))
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(fixture(0)).unwrap();
    let render = tree.render_id(root).unwrap();

    for turns in [0_i32, 2, 1, -1, 0] {
        tree.update(root, fixture(turns)).unwrap();
        assert_eq!(tree.render_id(root), Some(render));
        let (width, height) = if turns % 2 == 0 {
            (30., 70.)
        } else {
            (70., 30.)
        };
        for _ in 0..2 {
            assert_eq!(
                tree.min_intrinsic_width(render, 25.),
                Some(width),
                "turns={turns}"
            );
            assert_eq!(
                tree.max_intrinsic_width(render, 25.),
                Some(width),
                "turns={turns}"
            );
            assert_eq!(
                tree.min_intrinsic_height(render, 25.),
                Some(height),
                "turns={turns}"
            );
            assert_eq!(
                tree.max_intrinsic_height(render, 25.),
                Some(height),
                "turns={turns}"
            );
        }
    }
    assert_eq!(tree.element_layout_size(root), None);
}

#[test]
fn a_rotated_paragraph_forwards_the_same_cross_extent_and_preserves_min_and_max() {
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            RotatedBox::new(
                1,
                Widget::from(Text::new("abc def ghi").text_direction(TextDirection::Ltr))
                    .with_key("text"),
            )
            .into(),
        )
        .unwrap();
    let render = tree.render_id(root).unwrap();
    let label = tree
        .render_id(tree.element_with_key(&"text".into()).unwrap())
        .unwrap();
    for cross in [25., 200.] {
        assert_eq!(
            tree.min_intrinsic_width(render, cross),
            tree.min_intrinsic_height(label, cross)
        );
        assert_eq!(
            tree.max_intrinsic_width(render, cross),
            tree.max_intrinsic_height(label, cross)
        );
        assert_eq!(
            tree.min_intrinsic_height(render, cross),
            tree.min_intrinsic_width(label, cross)
        );
        assert_eq!(
            tree.max_intrinsic_height(render, cross),
            tree.max_intrinsic_width(label, cross)
        );
    }
    assert!(
        tree.min_intrinsic_width(render, 25.).unwrap()
            > tree.min_intrinsic_width(render, 200.).unwrap()
    );
    assert!(
        tree.max_intrinsic_height(render, 200.).unwrap()
            > tree.min_intrinsic_height(render, 200.).unwrap()
    );
}

#[test]
fn a_parent_flex_uses_the_rotated_childs_dimensions_for_its_intrinsics() {
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            Row::new([
                Widget::from(RotatedBox::new(1, SizedBox::new().width(30.).height(70.))),
                SizedBox::new().width(10.).height(40.).into(),
            ])
            .text_direction(TextDirection::Ltr)
            .into(),
        )
        .unwrap();
    let render = tree.render_id(root).unwrap();
    assert_eq!(tree.min_intrinsic_width(render, 100.), Some(80.));
    assert_eq!(tree.max_intrinsic_width(render, 100.), Some(80.));
}

#[test]
fn a_rotated_box_without_a_child_has_zero_intrinsics_at_any_cross_extent() {
    use incular_config::Constraints;
    use incular_core::Size;

    let mut tree = WidgetTree::new();
    let root = tree.mount(RotatedBox::without_child(1).into()).unwrap();
    let render = tree.render_id(root).unwrap();
    for cross in [0., 25., f32::INFINITY] {
        assert_eq!(tree.min_intrinsic_width(render, cross), Some(0.));
        assert_eq!(tree.max_intrinsic_width(render, cross), Some(0.));
        assert_eq!(tree.min_intrinsic_height(render, cross), Some(0.));
        assert_eq!(tree.max_intrinsic_height(render, cross), Some(0.));
    }
    let bounds = Constraints::new(5., 100., 10., 150.);
    assert_eq!(
        tree.dry_layout_size(render, bounds),
        Some(Size::new(5., 10.))
    );
    tree.layout(bounds).unwrap();
    assert_eq!(tree.render_size(render), Some(Size::new(5., 10.)));
}

#[test]
fn quarter_turns_keep_half_open_hit_edges_and_local_coordinates() {
    use std::{cell::RefCell, rc::Rc, time::Instant};

    use incular_config::{Alignment, Constraints, TextDirection};
    use incular_core::{Color, Offset, PointerDeviceKind, PointerPhase, Size};
    use incular_widgets::{HitTestBehavior, Listener, Positioned, RawPointerEvent, Stack, Widget};

    let events = Rc::new(RefCell::new(Vec::new()));
    let scene = |turns| {
        let child = Listener::new(Widget::box_(Size::new(20., 30.), Color::WHITE))
            .behavior(HitTestBehavior::Opaque)
            .on_pointer_down({
                let events = events.clone();
                move |event| events.borrow_mut().push(event.local_position)
            });
        let rotate = Widget::from(RotatedBox::new(turns, child)).with_key("rotating");
        Stack::new([Positioned::new(rotate).left(30.).top(20.)])
            .alignment(Alignment::TOP_LEFT)
            .text_direction(TextDirection::Ltr)
            .into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(0)).unwrap();
    let bounds = Constraints::tight(Size::new(120., 90.));
    let mut original = None;
    let mut pointer = 0;
    for turns in [0_i32, 1, 2, 3, -1] {
        tree.update(root, scene(turns)).unwrap();
        tree.layout(bounds).unwrap();
        let _ = tree.paint();
        let id = tree
            .render_id(tree.element_with_key(&"rotating".into()).unwrap())
            .unwrap();
        assert_eq!(id, *original.get_or_insert(id));
        let (w, h) = if turns.rem_euclid(2) == 0 {
            (20., 30.)
        } else {
            (30., 20.)
        };
        assert_eq!(tree.render_size(id), Some(Size::new(w, h)));
        for (x, y) in [
            (0., h / 2.),
            (0.25, h / 2.),
            (w - 0.25, h / 2.),
            (w, h / 2.),
            (w / 2., 0.),
            (w / 2., 0.25),
            (w / 2., h - 0.25),
            (w / 2., h),
            (0., 0.),
            (0.25, 0.25),
        ] {
            let local = match turns.rem_euclid(4) {
                0 => Offset::new(x, y),
                1 => Offset::new(y, 30. - x),
                2 => Offset::new(20. - x, 30. - y),
                _ => Offset::new(20. - y, x),
            };
            let hit = (0. ..w).contains(&x)
                && (0. ..h).contains(&y)
                && (0. ..20.).contains(&local.x)
                && (0. ..30.).contains(&local.y);
            pointer += 1;
            let point = Offset::new(30. + x, 20. + y);
            for (phase, buttons) in [(PointerPhase::Down, 1), (PointerPhase::Up, 0)] {
                tree.dispatch_raw_pointer(RawPointerEvent::new(
                    pointer,
                    1,
                    PointerDeviceKind::Touch,
                    buttons,
                    point,
                    phase,
                    Instant::now(),
                ));
            }
            let seen = events.take();
            if hit {
                assert_eq!(seen, [local], "turn {turns} at ({x},{y})");
            } else {
                assert!(seen.is_empty(), "turn {turns} at ({x},{y}) hit {seen:?}");
            }
        }
    }
}
