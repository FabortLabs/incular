use incular_config::Constraints;
use incular_core::{Color, Offset, Size};
use incular_widgets::{Positioned, Stack, Widget, internal::WidgetTree};

fn stack(middle: bool, offset: f32) -> Widget {
    let tile = |key: &'static str, left| {
        Widget::from(
            Positioned::new(Widget::box_(Size::new(10., 12.), Color::WHITE))
                .left(left)
                .top(1.),
        )
        .with_key(key)
    };
    let mut children = vec![tile("left", 5.)];
    if middle {
        children.push(tile("middle", offset));
    }
    children.push(tile("right", 85.));
    Stack::new(children).into()
}

#[test]
fn removing_the_middle_retires_render_and_parent_data_without_changing_neighbors() {
    let mut tree = WidgetTree::new();
    let root = tree.mount(stack(true, 40.)).unwrap();
    let layout = |tree: &mut WidgetTree| {
        tree.layout(Constraints::tight(Size::new(100., 20.)))
            .unwrap()
    };
    layout(&mut tree);
    assert!(
        tree.stack_parent_data(root).is_none(),
        "root isn't a Stack child"
    );
    let [left, middle, right] = <[_; 3]>::try_from(tree.children(root).unwrap()).unwrap();
    let middle_render = tree.render_id(middle).unwrap();
    assert!(tree.render_object_kind(middle_render).is_some());
    assert_eq!(
        tree.stack_parent_data(middle).unwrap().offset,
        Offset::new(40., 1.)
    );

    tree.update(root, stack(false, 0.)).unwrap();
    layout(&mut tree);
    assert_eq!(tree.children(root).unwrap(), &[left, right]);
    assert!(!tree.element_exists(middle));
    assert!(tree.render_object_kind(middle_render).is_none());
    assert!(tree.stack_parent_data(middle).is_none());
    for (child, x) in [(left, 5.), (right, 85.)] {
        assert_eq!(
            tree.stack_parent_data(child).unwrap().offset,
            Offset::new(x, 1.)
        );
    }

    tree.update(root, stack(true, 36.)).unwrap();
    layout(&mut tree);
    let [left_after, inserted, right_after] =
        <[_; 3]>::try_from(tree.children(root).unwrap()).unwrap();
    assert_eq!((left_after, right_after), (left, right));
    assert_ne!(inserted, middle);
    assert_ne!(tree.render_id(inserted).unwrap(), middle_render);
    assert_eq!(
        tree.stack_parent_data(inserted).unwrap().offset,
        Offset::new(36., 1.)
    );
    assert!(tree.stack_parent_data(middle).is_none());
}
