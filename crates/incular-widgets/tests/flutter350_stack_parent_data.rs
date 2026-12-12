//! Live parent data for the pinned Flutter widgets/parent_data_test.dart.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Offset, Size};
use incular_widgets::{
    BoxDecoration, Builder, Container, DecoratedBox, Positioned, Stack, StateSetter,
    StatefulBuilder, Widget,
    internal::{GlobalKey, Key, RenderKind, WidgetTree},
};

const RED: Color = Color::rgba(255, 0, 0, 255);
const GREEN: Color = Color::rgba(0, 255, 0, 255);
const BLUE: Color = Color::rgba(0, 0, 255, 255);

fn decorate(color: Color, key: impl Into<Key>) -> Widget {
    Widget::from(DecoratedBox::empty().decoration(BoxDecoration::new().color(color))).with_key(key)
}

#[derive(Clone, Copy, Debug)]
struct Edges {
    left: Option<f32>,
    top: Option<f32>,
    right: Option<f32>,
    bottom: Option<f32>,
}

const PLAIN: Edges = Edges {
    left: None,
    top: None,
    right: None,
    bottom: None,
};

fn position(edges: Edges, child: impl Into<Widget>) -> Widget {
    let mut p = Positioned::new(child);
    if let Some(left) = edges.left {
        p = p.left(left);
    }
    if let Some(top) = edges.top {
        p = p.top(top);
    }
    if let Some(right) = edges.right {
        p = p.right(right);
    }
    if let Some(bottom) = edges.bottom {
        p = p.bottom(bottom);
    }
    p.into()
}

fn stack(children: impl IntoIterator<Item = Widget>) -> Widget {
    Stack::new(children.into_iter().collect::<Vec<_>>())
        .text_direction(TextDirection::Ltr)
        .into()
}

fn frame(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
}

fn expect_position(tree: &WidgetTree, key: impl Into<Key>, expected: Edges, x: f32, y: f32) {
    let element = tree
        .element_with_key(&key.into())
        .expect("mounted decorated child");
    let render = tree.render_id(element).unwrap();
    assert!(matches!(
        tree.render_object_kind(render),
        Some(RenderKind::Decorated { .. })
    ));
    let data = tree
        .stack_parent_data(element)
        .expect("child reads live Stack parent data");
    let p = data.positioning;
    assert_eq!(
        [p.left, p.top, p.right, p.bottom, p.width, p.height],
        [
            expected.left,
            expected.top,
            expected.right,
            expected.bottom,
            None,
            None
        ],
    );
    assert_eq!(data.offset, Offset::new(x, y));
    assert_eq!(tree.element_bounds(element).unwrap().origin, data.offset);
}

#[test]
fn parent_data_follows_live_stack_updates_through_wrappers_and_flips() {
    let a = decorate(RED, "A");
    let b = decorate(GREEN, "B");
    let c = decorate(BLUE, "C");
    let lt = Edges {
        left: Some(10.),
        top: Some(10.),
        ..PLAIN
    };
    let rb = Edges {
        right: Some(7.),
        bottom: Some(5.),
        ..PLAIN
    };
    let higher = Edges {
        right: Some(8.),
        bottom: Some(6.),
        ..PLAIN
    };
    let across = Edges {
        left: Some(10.),
        right: Some(10.),
        ..PLAIN
    };
    let wide = Edges {
        left: Some(11.),
        right: Some(12.),
        ..PLAIN
    };
    let right = Edges {
        right: Some(10.),
        ..PLAIN
    };
    let down = Edges {
        top: Some(8.),
        ..PLAIN
    };
    let first = stack([a.clone(), position(lt, b.clone()), c.clone()]);
    let mut tree = WidgetTree::new();
    let root = tree.mount(first.clone()).unwrap();
    let frames = [
        (first, [(PLAIN, 0., 0.), (lt, 10., 10.), (PLAIN, 0., 0.)]),
        (
            stack([position(rb, a.clone()), position(lt, b.clone()), c.clone()]),
            [(rb, 793., 595.), (lt, 10., 10.), (PLAIN, 0., 0.)],
        ),
        (
            stack([position(rb, a.clone()), position(lt, b.clone()), c.clone()]),
            [(rb, 793., 595.), (lt, 10., 10.), (PLAIN, 0., 0.)],
        ),
        (
            stack([
                position(higher, a.clone()),
                position(across, b.clone()),
                c.clone(),
            ]),
            [(higher, 792., 594.), (across, 10., 0.), (PLAIN, 0., 0.)],
        ),
        (
            stack([
                a.clone(),
                position(wide, Container::new().child(b.clone())),
                c.clone(),
            ]),
            [(PLAIN, 0., 0.), (wide, 11., 0.), (PLAIN, 0., 0.)],
        ),
        (
            stack([
                a,
                position(right, Container::new().child(b)),
                Builder::new(move |_| position(down, c.clone())).into(),
            ]),
            [(PLAIN, 0., 0.), (right, 790., 0.), (down, 0., 8.)],
        ),
    ];
    for (index, (scene, expected)) in frames.into_iter().enumerate() {
        if index > 0 {
            tree.update(root, scene).unwrap();
        }
        frame(&mut tree);
        assert_eq!(tree.children(root).unwrap().len(), expected.len());
        for (key, (edges, x, y)) in ["A", "B", "C"].into_iter().zip(expected) {
            expect_position(&tree, key, edges, x, y);
        }
    }

    let saved: Rc<RefCell<Option<StateSetter>>> = Rc::default();
    let use_right = Rc::new(Cell::new(false));
    let flip = StatefulBuilder::new({
        let (saved, use_right) = (saved.clone(), use_right.clone());
        move |_, setter| {
            saved.replace(Some(setter));
            decorate(if use_right.get() { GREEN } else { RED }, "flip")
        }
    });
    for (edges, x, y) in [
        (right, 790., 0.),
        (
            Edges {
                top: Some(7.),
                ..PLAIN
            },
            0.,
            7.,
        ),
    ] {
        tree.update(root, stack([position(edges, flip.clone())]))
            .unwrap();
        frame(&mut tree);
        assert_eq!(tree.children(root).unwrap().len(), 1);
        expect_position(&tree, "flip", edges, x, y);
        let element = tree.element_with_key(&Key::from("flip")).unwrap();
        let setter = saved.borrow().clone().unwrap();
        assert!(setter.set_state(|| use_right.set(!use_right.get())));
        frame(&mut tree);
        assert_eq!(tree.element_with_key(&Key::from("flip")), Some(element));
        let render = tree.render_id(element).unwrap();
        assert!(
            matches!(tree.render_object_kind(render), Some(RenderKind::Decorated { background: Some(incular_rendering::Brush::Solid(color)), .. }) if *color == if use_right.get() { GREEN } else { RED }),
            "the actual stateful child did not rebuild",
        );
        expect_position(&tree, "flip", edges, x, y);
    }

    tree.update(root, stack([])).unwrap();
    frame(&mut tree);
    assert!(tree.children(root).unwrap().is_empty());
    assert!(tree.element_with_key(&Key::from("flip")).is_none());
}

#[test]
fn a_globally_keyed_decoration_moves_under_and_out_of_the_positioned_box() {
    let key = GlobalKey::new();
    let edges = Edges {
        left: Some(10.),
        top: Some(10.),
        ..PLAIN
    };
    let scene = |wrapped| {
        let a = decorate(RED, key);
        let actual = if wrapped {
            Widget::from(DecoratedBox::new(a).decoration(BoxDecoration::new().color(GREEN)))
                .with_key("B")
        } else {
            a
        };
        stack([position(edges, actual)])
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(false)).unwrap();
    frame(&mut tree);
    let initial = tree.element_with_key(&key.into()).unwrap();
    let render = tree.render_id(initial).unwrap();
    expect_position(&tree, key, edges, 10., 10.);

    for wrapped in [true, false] {
        tree.update(root, scene(wrapped)).unwrap();
        frame(&mut tree);
        assert_eq!(tree.children(root).unwrap().len(), 1);
        assert_eq!(tree.element_with_key(&key.into()), Some(initial));
        assert_eq!(tree.render_id(initial), Some(render));
        if wrapped {
            expect_position(&tree, "B", edges, 10., 10.);
            assert!(
                tree.stack_parent_data(initial).is_none(),
                "nested child must not inherit its grandparent's slot"
            );
            assert_eq!(
                tree.element_bounds(initial).unwrap().origin,
                Offset::new(10., 10.)
            );
        } else {
            expect_position(&tree, key, edges, 10., 10.);
            assert!(tree.element_with_key(&Key::from("B")).is_none());
        }
    }
}

#[test]
fn a_positioned_descendant_uses_the_new_data_owner_when_moving_to_an_indexed_stack() {
    use incular_widgets::{Directionality, IndexedStack};

    let key = GlobalKey::new();
    let child = || decorate(RED, key);
    let wrap = |child: Widget| Widget::from(Directionality::new(TextDirection::Ltr, child));
    let mut tree = WidgetTree::new();
    let root = tree.mount(wrap(stack([child()]))).unwrap();
    frame(&mut tree);
    let element = tree.element_with_key(&key.into()).unwrap();
    let render = tree.render_id(element);
    expect_position(&tree, key, PLAIN, 0., 0.);

    let first = Edges {
        left: Some(7.),
        top: Some(11.),
        ..PLAIN
    };
    tree.update(root, wrap(stack([position(first, child())])))
        .unwrap();
    frame(&mut tree);
    assert_eq!(tree.element_with_key(&key.into()), Some(element));
    expect_position(&tree, key, first, 7., 11.);

    let next = Edges {
        left: Some(19.),
        top: Some(23.),
        ..PLAIN
    };
    tree.update(
        root,
        wrap(
            IndexedStack::new([position(next, child())])
                .text_direction(TextDirection::Ltr)
                .into(),
        ),
    )
    .unwrap();
    frame(&mut tree);
    assert_eq!(tree.element_with_key(&key.into()), Some(element));
    assert_eq!(tree.render_id(element), render);
    expect_position(&tree, key, next, 19., 23.);
    tree.verify_invariants().unwrap();
}
