//! A rebuild that describes a subtree again as it was leaves it alone.

use std::{
    cell::Cell,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use incular_config::{Constraints, CrossAxisAlignment, EdgeInsets, TextDirection};
use incular_core::{Color, Rect, Size};
use incular_rendering::Canvas;
use incular_widgets::{
    BorderRadius, BorderSide, BoxDecoration, BoxShape, Column, Container, CustomBoxBorder,
    CustomBoxBorderHandle, Directionality, GestureDetector, GlobalKey, Padding, Text, Widget,
    internal::{ElementId, Key, WidgetTree},
};

fn frame(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(Size::new(400., 4000.)))
        .expect("layout");
    let _ = tree.paint();
}

fn mounted(widget: Widget) -> (WidgetTree, ElementId) {
    let mut tree = WidgetTree::new();
    let root = tree.mount(widget).expect("mount");
    frame(&mut tree);
    (tree, root)
}

fn text(label: impl Into<String>) -> Widget {
    Text::new(label).text_direction(TextDirection::Ltr).into()
}

/// A row of nested wrappers, built from scratch every time.
fn row(index: usize, label: &str) -> Widget {
    Padding::all(
        4.,
        Column::new([
            Padding::all(1., text(format!("row {index}"))),
            Padding::all(2., text(label)),
        ]),
    )
    .into()
}

fn rows(count: usize, changed: usize, label: &str) -> Widget {
    Column::new((0..count).map(|index| row(index, if index == changed { label } else { "same" })))
        .into()
}

#[test]
fn only_the_path_to_a_change_rebuilds() {
    let (mut tree, root) = mounted(rows(50, 20, "before"));
    let before = tree.diagnostics();

    tree.update(root, rows(50, 20, "after")).expect("update");
    frame(&mut tree);

    let after = tree.diagnostics();
    // The outer column, the row's padding and column, the inner padding and
    // the text itself.
    assert_eq!(after.rebuilds - before.rebuilds, 5);
    // The other rows, and the first line of the changed one.
    assert_eq!(
        after.identical_child_bailouts - before.identical_child_bailouts,
        50
    );
    assert_eq!(after.elements_created, before.elements_created);

    // What was compared once is not taken for granted the next time.
    tree.update(root, rows(50, 20, "same"))
        .expect("change back");
    tree.update(root, rows(50, 21, "later")).expect("other row");
    assert_eq!(tree.diagnostics().rebuilds - after.rebuilds, 10);
}

#[test]
fn a_new_callback_deep_in_an_equal_looking_subtree_is_used() {
    let taps = Rc::new(Cell::new(0));
    let build = |step: u32| -> Widget {
        let taps = taps.clone();
        Column::new([Padding::all(
            4.,
            Padding::all(
                4.,
                GestureDetector::new(Widget::box_(Size::new(80., 80.), Color::WHITE))
                    .on_tap(move || taps.set(taps.get() + step)),
            ),
        )])
        .into()
    };
    let (mut tree, root) = mounted(build(1));
    let before = tree.diagnostics();
    tree.update(root, build(10)).expect("update");
    frame(&mut tree);
    assert!(
        tree.diagnostics().rebuilds - before.rebuilds >= 4,
        "every element down to the detector takes its new description"
    );
}

#[test]
fn a_parent_takes_back_a_child_that_was_updated_on_its_own() {
    let build = || -> Widget { Column::new([row(0, "described"), row(1, "same")]).into() };
    let (mut tree, root) = mounted(build());
    let mut id = root;
    for slot in [0, 0, 1, 0] {
        id = tree.children(id).expect("children")[slot];
    }
    let described = tree.element_bounds(id).expect("text bounds").size.width;
    tree.update(id, text("a much longer label of its own"))
        .expect("update of one element");
    frame(&mut tree);
    let own = tree.element_bounds(id).expect("text bounds").size.width;
    assert!(own > described);

    tree.update(root, build()).expect("update of the root");
    frame(&mut tree);
    assert_eq!(
        tree.element_bounds(id).expect("text bounds").size.width,
        described
    );
}

#[test]
fn a_global_key_in_an_equal_subtree_can_still_move_away() {
    let key = GlobalKey::new();
    let keyed = || text("moves").with_key(Key::from(key));
    let holder = |child: Option<Widget>| -> Widget {
        Padding::all(3., Column::new(child.into_iter().chain([text("stays")]))).into()
    };
    let (mut tree, root) = mounted(Column::new([holder(Some(keyed())), holder(None)]).into());
    let element = tree
        .element_with_key(&Key::from(key))
        .expect("keyed element");
    tree.update(
        root,
        Column::new([holder(None), holder(Some(keyed()))]).into(),
    )
    .expect("move");
    frame(&mut tree);
    assert_eq!(tree.element_with_key(&Key::from(key)), Some(element));

    // Equal but for a second use of the key further down.
    tree.update(
        root,
        Column::new([holder(None), holder(Some(keyed())), holder(Some(keyed()))]).into(),
    )
    .expect_err("one key names one element");
}

#[test]
fn a_rejected_update_applies_once_it_is_valid() {
    let key = GlobalKey::new();
    let keyed = || text("one").with_key(Key::from(key));
    let build = |label: &str, twice: bool| -> Widget {
        let holder = Padding::all(3., Column::new([text(label), keyed()]));
        Column::new([holder.into(), if twice { keyed() } else { text("other") }]).into()
    };
    let (mut tree, root) = mounted(build("before", false));
    let holder = tree.children(root).expect("children")[0];
    let column = tree.children(holder).expect("column")[0];
    let label = tree.children(column).expect("label")[0];
    let before = tree.element_bounds(label).expect("bounds").size.width;

    tree.update(root, build("a much longer label", true))
        .expect_err("one key names one element");
    tree.update(root, build("a much longer label", false))
        .expect("repeated without the second use");
    frame(&mut tree);
    assert!(tree.element_bounds(label).expect("bounds").size.width > before);
    assert_eq!(
        tree.element_with_key(&Key::from(key)),
        Some(tree.children(column).expect("keyed")[1])
    );
}

/// Counts how often its value is compared.
#[derive(Clone, Debug)]
struct CountedBorder(Arc<AtomicUsize>);

impl CustomBoxBorder for CountedBorder {
    fn top(&self) -> BorderSide {
        BorderSide::solid(Color::WHITE, 0.)
    }
    fn bottom(&self) -> BorderSide {
        self.top()
    }
    fn is_uniform(&self) -> bool {
        true
    }
    fn dimensions(&self, _: Option<TextDirection>) -> EdgeInsets {
        EdgeInsets::all(0.)
    }
    fn paint(
        &self,
        _: &mut Canvas,
        _: Rect,
        _: Option<TextDirection>,
        _: BoxShape,
        _: Option<BorderRadius>,
    ) -> bool {
        false
    }
    fn scale(&self, _: f32) -> CustomBoxBorderHandle {
        CustomBoxBorderHandle::new(self.clone())
    }
    fn same_value(&self, _: &dyn CustomBoxBorder) -> bool {
        self.0.fetch_add(1, Ordering::Relaxed);
        true
    }
}

#[test]
fn a_deep_change_does_not_compare_the_subtree_at_every_ancestor() {
    let comparisons = Arc::new(AtomicUsize::new(0));
    let chain = |depth: usize, leaf: &str| {
        (0..depth).fold(text(leaf), |child, _| {
            Container::new()
                .decoration(BoxDecoration::new().custom_border(CountedBorder(comparisons.clone())))
                .child(child)
                .into()
        })
    };
    let compared = |depth: usize| {
        let mut tree = WidgetTree::new();
        let root = tree.mount(chain(depth, "before")).expect("mount");
        comparisons.store(0, Ordering::Relaxed);
        tree.update(root, chain(depth, "after")).expect("update");
        comparisons.load(Ordering::Relaxed)
    };
    // Deeper than one comparison looks, too.
    for (shallow, deep) in [(25, 50), (150, 300)] {
        let (few, many) = (compared(shallow), compared(deep));
        assert!(few > 0);
        assert!(
            many <= few * 5 / 2,
            "twice as deep compares about twice as much: {few} -> {many}"
        );
    }
}

#[test]
fn a_scope_above_an_equal_subtree_still_reaches_it() {
    let build = |direction| -> Widget {
        let column = Column::new([Padding::all(
            4.,
            Widget::box_(Size::new(20., 20.), Color::WHITE),
        )])
        .cross_axis_alignment(CrossAxisAlignment::Start);
        Directionality::new(direction, column).into()
    };
    let (mut tree, root) = mounted(build(TextDirection::Ltr));
    let column = tree.children(root).expect("scope child")[0];
    let child = tree.children(column).expect("column child")[0];
    let left = |tree: &WidgetTree| tree.element_bounds(child).expect("bounds").origin.x;
    assert_eq!(left(&tree), 0.);
    tree.update(root, build(TextDirection::Rtl))
        .expect("update");
    frame(&mut tree);
    assert_eq!(left(&tree), 400. - 28.);
}
