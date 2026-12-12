//! Mounted semantic tree comparisons against the pinned general widget fixtures.
use incular_config::{Constraints, TextDirection};
use incular_core::{Offset, Size, time::Instant};
use incular_widgets::{
    CustomMultiChildLayout, Directionality, LayoutId, MultiChildLayoutContext,
    MultiChildLayoutDelegate, Semantics, SizedBox, Widget, internal::WidgetTree,
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};
const LABEL: &str = "label";

fn frame(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(VIEW)).unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    tree.update_semantics();
}

#[test]
fn retiring_a_child_semantic_boundary_does_not_leave_a_second_label() {
    let scene = |independent| {
        let child = Widget::from(
            Semantics::new(SizedBox::square(100.))
                .container(independent)
                .label(LABEL),
        )
        .with_key("child");
        let outer = Semantics::new(child).container(true);
        let outer = if independent {
            outer.label(LABEL)
        } else {
            outer
        };
        Widget::from(Directionality::new(
            TextDirection::Ltr,
            Widget::from(outer).with_key("parent"),
        ))
    };

    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(true)).unwrap();
    frame(&mut tree);
    let child_element = tree.element_with_key(&"child".into()).unwrap();
    let [parent] = tree.semantics().roots() else {
        panic!("one outer semantic boundary");
    };
    let parent = *parent;
    let [child] = tree.semantics().node(parent).unwrap().children.as_slice() else {
        panic!("one independent nested semantic node");
    };
    let child = *child;
    assert_eq!(
        tree.semantics().node(parent).unwrap().label.as_deref(),
        Some(LABEL)
    );
    assert_eq!(
        tree.semantics().node(child).unwrap().label.as_deref(),
        Some(LABEL)
    );

    tree.update(root, scene(false)).unwrap();
    frame(&mut tree);
    assert_eq!(tree.element_with_key(&"child".into()), Some(child_element));
    assert_eq!(tree.semantics().roots(), [parent]);
    assert_eq!(
        tree.semantics().node(parent).unwrap().label.as_deref(),
        Some(LABEL)
    );
    assert!(tree.semantics().node(parent).unwrap().children.is_empty());
    assert!(tree.semantics().node(child).is_none());
}

#[derive(PartialEq)]
struct Places(Vec<(&'static str, Offset, Size)>);

impl MultiChildLayoutDelegate for Places {
    fn perform_layout(&self, size: Size, children: &mut MultiChildLayoutContext<'_>) {
        for &(id, offset, _) in &self.0 {
            let _ = children.layout_child(id, Constraints::loose(size));
            children.position_child(id, offset);
        }
    }

    fn should_relayout(&self, old: &Self) -> bool {
        self != old
    }
}

fn order(direction: TextDirection, positions: &[(&'static str, f32, f32, f32)], expected: &str) {
    let parts: Vec<_> = positions
        .iter()
        .map(|&(label, x, y, side)| (label, Offset::new(x, y), Size::new(side, side)))
        .collect();
    let children: Vec<_> = parts
        .iter()
        .map(|&(label, _, size)| {
            LayoutId::new(
                label,
                Semantics::new(SizedBox::from_size(size))
                    .container(true)
                    .explicit_child_nodes(true)
                    .label(label),
            )
        })
        .collect();
    let mut tree = WidgetTree::new();
    tree.mount(
        Directionality::new(
            direction,
            Semantics::new(CustomMultiChildLayout::new(Places(parts), children))
                .text_direction(direction),
        )
        .into(),
    )
    .unwrap();
    frame(&mut tree);
    let semantics = tree.semantics();
    let [scope] = semantics.roots() else {
        panic!(
            "one application semantics scope, got {:?}",
            semantics.roots()
        );
    };
    let scope = semantics.node(*scope).unwrap();
    assert_eq!(scope.state.text_direction, Some(direction));
    assert!(scope.label.is_none());
    let actual: Vec<_> = scope
        .children
        .iter()
        .map(|id| {
            let leaf = semantics.node(*id).unwrap();
            assert!(leaf.children.is_empty());
            leaf.label.as_deref().unwrap()
        })
        .collect();
    assert_eq!(
        actual,
        expected.split_whitespace().collect::<Vec<_>>(),
        "{direction:?} {positions:?}"
    );
}

#[test]
fn semantic_reading_order_uses_rows_columns_and_vertical_overlap() {
    use TextDirection::{Ltr, Rtl};
    let horizontal = [("A", 0., 0., 10.), ("B", 20., 0., 10.)];
    order(Ltr, &horizontal, "A B");
    order(Rtl, &horizontal, "B A");
    let vertical = [("A", 0., 0., 10.), ("B", 0., 20., 10.)];
    order(Ltr, &vertical, "A B");
    order(Rtl, &vertical, "A B");
    let grid = [
        ("A", 0., 0., 10.),
        ("B", 20., 0., 10.),
        ("C", 0., 20., 10.),
        ("D", 20., 20., 10.),
    ];
    order(Ltr, &grid, "A B C D");
    order(Rtl, &grid, "B A D C");
    let overlap = [("A", 0., 0., 10.), ("B", 20., 5., 10.), ("C", 40., 0., 10.)];
    order(Ltr, &overlap, "A B C");
    order(Rtl, &overlap, "C B A");
}

#[test]
fn semantic_groups_order_an_overlapping_two_row_knot_before_the_next_row() {
    use TextDirection::{Ltr, Rtl};
    let geometry = [
        ("A", 0., 0., 10.),
        ("B", 20., 0., 10.),
        ("C", 40., 0., 10.),
        ("D", 60., 0., 10.),
        ("E", 0., 20., 10.),
        ("F", 20., 20., 20.),
        ("G", 60., 20., 10.),
        ("H", 0., 40., 10.),
        ("I", 60., 40., 10.),
        ("J", 0., 60., 10.),
        ("K", 20., 60., 10.),
        ("L", 40., 60., 10.),
        ("M", 60., 60., 10.),
    ];
    order(Ltr, &geometry, "A B C D E F G H I J K L M");
    order(Rtl, &geometry, "D C B A G F E I H M L K J");
}

#[test]
fn semantic_knot_sorts_two_overlapping_boxes_in_all_eight_octants() {
    use TextDirection::{Ltr, Rtl};
    let pi = std::f64::consts::PI;
    for i in 0..8 {
        let angle = -pi + pi / 8. + f64::from(i) * pi / 4.;
        let x = (10. + angle.cos() * 1.5) as f32;
        let y = (10. + angle.sin() * 1.5) as f32;
        let positions = [("A", 10., 10., 10.), ("B", x, y, 10.)];
        order(
            Ltr,
            &positions,
            if (3..=6).contains(&i) { "A B" } else { "B A" },
        );
        order(
            Rtl,
            &positions,
            if (1..=4).contains(&i) { "B A" } else { "A B" },
        );
    }
}
