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
