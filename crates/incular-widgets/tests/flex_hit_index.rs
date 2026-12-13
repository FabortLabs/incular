//! Hit testing in long Rows and Columns. A Flex with many children indexes
//! them along its main axis and visits only those under the pointer, so a
//! hit must land on exactly the child a walk over every child would reach:
//! the last painted child whose box holds the point, or a child that takes
//! hits outside its box.

use incular_config::{Constraints, VerticalDirection};
use incular_core::{Color, Offset, Size};
use incular_widgets::{
    Column, Row, Transform, Widget,
    internal::{ElementId, WidgetTree},
};

const ROWS: usize = 200;
const EXTENT: f32 = 10.;

fn cell(index: usize) -> Widget {
    // Varying extents keep the boxes from lining up with a fixed grid.
    let extent = EXTENT + (index % 3) as f32;
    Widget::box_(Size::new(extent, extent), Color::WHITE)
}

fn column(rows: impl IntoIterator<Item = Widget>) -> Widget {
    Column::new(rows.into_iter().collect::<Vec<_>>()).into()
}

fn mount(widget: Widget, size: Size) -> WidgetTree {
    let mut tree = WidgetTree::new();
    tree.mount(widget).expect("mount");
    tree.layout(Constraints::tight(size)).expect("layout");
    tree
}

/// The flex child `tree` hits at `point`: the hit element, or the child it
/// lies in. `hit_test` and `pointer_hit_test` must agree on the target.
fn hit(tree: &WidgetTree, point: Offset) -> Option<ElementId> {
    let target = tree.hit_test(point);
    assert_eq!(
        target,
        tree.pointer_hit_test(point).target(),
        "hit_test and pointer_hit_test at {point:?}"
    );
    let root = tree.root().expect("root");
    let mut element = tree.element_for_render(target?).expect("hit element");
    while let Some(parent) = tree.parent(element).filter(|&parent| parent != root) {
        element = parent;
    }
    Some(element)
}

/// The last child whose laid-out box holds `point`, as a walk over every
/// child finds it.
fn walked(tree: &WidgetTree, children: &[ElementId], point: Offset) -> Option<ElementId> {
    children.iter().rev().copied().find(|&child| {
        let bounds = tree.element_bounds(child).expect("child bounds");
        point.x >= bounds.origin.x
            && point.y >= bounds.origin.y
            && point.x < bounds.origin.x + bounds.size.width
            && point.y < bounds.origin.y + bounds.size.height
    })
}

/// Points on, just inside and just outside every child edge along `main`,
/// plus a sweep across the whole extent.
fn probes(tree: &WidgetTree, children: &[ElementId], horizontal: bool) -> Vec<Offset> {
    let at = |main: f32, cross: f32| {
        if horizontal {
            Offset::new(main, cross)
        } else {
            Offset::new(cross, main)
        }
    };
    let mut points = Vec::new();
    for &child in children {
        let bounds = tree.element_bounds(child).expect("child bounds");
        let (start, extent, cross) = if horizontal {
            (bounds.origin.x, bounds.size.width, bounds.origin.y)
        } else {
            (bounds.origin.y, bounds.size.height, bounds.origin.x)
        };
        for main in [
            start - 0.01,
            start,
            start + 0.5,
            start + extent - 0.01,
            start + extent,
        ] {
            points.push(at(main, cross + 1.));
            points.push(at(main, cross + 11.5));
        }
    }
    points.extend((0..1_000).map(|step| at(step as f32 * 2.37, 4.)));
    points
}

fn assert_hits_match_walk(tree: &WidgetTree, horizontal: bool) {
    let root = tree.root().expect("root");
    let children = tree.children(root).expect("flex children").to_vec();
    assert!(
        children.len() >= 32,
        "the flex is long enough to be indexed"
    );
    let mut hits = 0;
    for point in probes(tree, &children, horizontal) {
        let expected = walked(tree, &children, point);
        hits += usize::from(expected.is_some());
        assert_eq!(hit(tree, point), expected, "hit at {point:?}");
    }
    assert!(hits > ROWS, "the probes land on children");
}

#[test]
fn a_long_column_hits_the_child_under_the_pointer() {
    let tree = mount(column((0..ROWS).map(cell)), Size::new(40., 4_000.));
    assert_hits_match_walk(&tree, false);
}

#[test]
fn a_long_row_hits_the_child_under_the_pointer() {
    let row = Row::new((0..ROWS).map(cell).collect::<Vec<_>>())
        .text_direction(incular_widgets::TextDirection::Rtl);
    let tree = mount(row.into(), Size::new(4_000., 40.));
    assert_hits_match_walk(&tree, true);
}

#[test]
fn an_upward_spaced_column_hits_the_child_under_the_pointer() {
    let column = Column::new((0..ROWS).map(cell).collect::<Vec<_>>())
        .vertical_direction(VerticalDirection::Up)
        .spacing(3.);
    let tree = mount(column.into(), Size::new(40., 4_000.));
    assert_hits_match_walk(&tree, false);
}

#[test]
fn a_child_translated_over_its_siblings_takes_their_hits() {
    // The 150th child paints over the 10th child's box, after it, so it
    // takes the hit there although its own layout box is far away.
    let translated = Transform::translation(
        Offset::new(0., -1_400.),
        Widget::box_(Size::new(20., 10.), Color::BLACK),
    );
    let rows = (0..ROWS).map(|index| {
        if index == 150 {
            translated.clone().into()
        } else {
            Widget::box_(Size::new(20., EXTENT), Color::WHITE)
        }
    });
    let tree = mount(column(rows), Size::new(40., 4_000.));
    let root = tree.root().expect("root");
    let children = tree.children(root).expect("column children").to_vec();

    let over_tenth = Offset::new(20., 105.);
    assert_eq!(
        hit(&tree, over_tenth),
        Some(children[150]),
        "the translated child paints on top and takes the hit"
    );
    // Its neighbours keep their own hits.
    assert_eq!(hit_at_row(&tree, &children, 149), Some(children[149]));
    assert_eq!(hit_at_row(&tree, &children, 151), Some(children[151]));
}

fn hit_at_row(tree: &WidgetTree, children: &[ElementId], row: usize) -> Option<ElementId> {
    let bounds = tree.element_bounds(children[row]).expect("row bounds");
    hit(tree, bounds.origin + Offset::new(1., 1.))
}

#[test]
fn moved_resized_and_reordered_children_are_hit_where_they_are_now() {
    let mut tree = mount(column((0..ROWS).map(cell)), Size::new(40., 4_000.));
    assert_hits_match_walk(&tree, false);
    let root = tree.root().expect("root");

    // Each change below moves children after the index was built.
    let updates: [Box<dyn Fn() -> Widget>; 3] = [
        // Taller first child: every later child moves down.
        Box::new(|| {
            column((0..ROWS).map(|index| {
                if index == 0 {
                    Widget::box_(Size::new(10., 95.), Color::WHITE)
                } else {
                    cell(index)
                }
            }))
        }),
        // Fewer children.
        Box::new(|| column((0..ROWS / 2).map(cell))),
        // More children, in reverse.
        Box::new(|| column((0..ROWS + 40).rev().map(cell))),
    ];
    for update in updates {
        tree.update(root, update()).expect("update");
        tree.layout(Constraints::tight(Size::new(40., 4_000.)))
            .expect("relayout");
        assert_hits_match_walk(&tree, false);
    }
}

/// `child` behind `depth` component builders, as a component's root is.
fn built(depth: usize, child: Widget) -> Widget {
    (0..depth).fold(child, |child, _| {
        incular_widgets::Builder::new(move |_| child.clone()).into()
    })
}

#[test]
fn a_long_column_of_components_hits_the_child_under_the_pointer() {
    // Every component's root is a builder; the index looks through them
    // to the box they build.
    let rows = (0..ROWS).map(|index| built(1 + index % 3, cell(index)));
    let tree = mount(column(rows), Size::new(40., 4_000.));
    assert_hits_match_walk(&tree, false);
}

#[test]
fn a_component_translated_over_its_siblings_takes_their_hits() {
    let rows = |translated_row: Option<usize>| {
        column((0..ROWS).map(move |index| {
            let content = if Some(index) == translated_row {
                Transform::translation(
                    Offset::new(0., -1_400.),
                    Widget::box_(Size::new(20., 10.), Color::BLACK),
                )
                .into()
            } else {
                Widget::box_(Size::new(20., EXTENT), Color::WHITE)
            };
            built(2, content)
        }))
    };
    let over_tenth = Offset::new(20., 105.);
    let size = Size::new(40., 4_000.);

    let mut tree = mount(rows(None), size);
    let root = tree.root().expect("root");
    let children = tree.children(root).expect("column children").to_vec();
    assert_eq!(hit(&tree, over_tenth), Some(children[10]), "index built");

    // The 150th component's content moves over the 10th child after the
    // index was built.
    tree.update(root, rows(Some(150))).expect("update");
    tree.layout(Constraints::tight(size)).expect("relayout");
    let children = tree.children(root).expect("column children").to_vec();
    assert_eq!(
        hit(&tree, over_tenth),
        Some(children[150]),
        "the translated component paints on top and takes the hit"
    );
    assert_eq!(hit_at_row(&tree, &children, 149), Some(children[149]));
    assert_eq!(hit_at_row(&tree, &children, 151), Some(children[151]));
}
