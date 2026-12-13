//! Mounted widget-level Viewport scenarios from Flutter's slivers_block_test.
use incular_config::{Constraints, TextDirection};
use incular_core::{Offset, Size};
use incular_rendering::PaintCommand;
use incular_widgets::{
    Directionality, GlobalKey, ScrollController, SizedBox, Sliver, SliverChildListDelegate,
    SliverList, SliverToBoxAdapter, Text, Viewport, Widget, internal::WidgetTree,
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

fn viewport(sliver: impl Sliver + 'static, controller: &ScrollController) -> Widget {
    Directionality::new(
        TextDirection::Ltr,
        Widget::from(
            Viewport::new([Box::new(sliver) as Box<dyn Sliver>]).controller(controller.clone()),
        )
        .with_key("actual viewport"),
    )
    .into()
}

fn row(name: &'static str, height: f32) -> Widget {
    SizedBox::new()
        .height(height)
        .child(Widget::from(Text::new(name)).with_key(name))
        .into()
}

fn frames(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(VIEW)).unwrap();
}

fn visible(tree: &WidgetTree, names: &[&'static str]) -> Vec<(&'static str, f32)> {
    let mut result: Vec<_> = names
        .iter()
        .filter_map(|&name| {
            let id = tree.element_with_key(&name.into())?;
            let bounds = tree.element_bounds(id)?;
            let point = tree
                .element_local_to_global(id, Offset::ZERO, None)
                .unwrap();
            (point.y < VIEW.height && point.y + bounds.size.height > 0.).then_some((name, point.y))
        })
        .collect();
    result.sort_by(|a, b| a.1.total_cmp(&b.1));
    result
}

fn compare_positions(explicit_delegate: bool) {
    let names = ["a", "b", "c", "d", "e"];
    let frozen = SliverChildListDelegate::new(names.map(|name| row(name, 400.)));
    let mut tree = WidgetTree::new();
    let mut root = None;
    for (offset, expected) in [
        (0., [("a", 0.), ("b", 400.)]),
        (200., [("a", -200.), ("b", 200.)]),
        (600., [("b", -200.), ("c", 200.)]),
        (900., [("c", -100.), ("d", 300.)]),
        (200., [("a", -200.), ("b", 200.)]),
    ] {
        let position = ScrollController::new().with_initial_scroll_offset(offset);
        let items = if explicit_delegate {
            SliverList::delegate(frozen.clone())
        } else {
            SliverList::list(names.map(|name| row(name, 400.)))
        };
        let scene = viewport(items, &position);
        if let Some(root) = root {
            tree.update(root, scene).unwrap();
        } else {
            root = Some(tree.mount(scene).unwrap());
        }
        frames(&mut tree);
        let vp = tree.element_with_key(&"actual viewport".into()).unwrap();
        assert_eq!(tree.element_bounds(vp).unwrap().size, VIEW);
        assert_eq!(position.offset(), offset);
        assert_eq!(visible(&tree, &names), expected);
        tree.verify_invariants().unwrap();
    }
}

#[test]
fn widget_viewport_places_the_eager_list_at_each_in_range_offset() {
    compare_positions(false);
}

#[test]
fn widget_viewport_places_a_shared_explicit_list_delegate_at_each_offset() {
    compare_positions(true);
}

#[test]
fn reordering_variable_height_rows_preserves_the_global_child_until_removed() {
    let key = GlobalKey::new();
    let pos = ScrollController::new();
    let scene = |names: &[&'static str]| {
        viewport(
            SliverList::list(names.iter().map(|name| match *name {
                "a" => row("a", 251.),
                "b" => row("b", 252.),
                "c" => row("c", 253.).with_key(key),
                _ => unreachable!(),
            })),
            &pos,
        )
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(&["a", "b", "c"])).unwrap();
    frames(&mut tree);
    let first = tree.element_with_key(&key.into()).unwrap();
    let render = tree.render_id(first);
    assert_eq!(
        visible(&tree, &["a", "b", "c"]),
        [("a", 0.), ("b", 251.), ("c", 503.)]
    );
    for (order, expected) in [
        (["c", "a", "b"], [("c", 0.), ("a", 253.), ("b", 504.)]),
        (["a", "c", "b"], [("a", 0.), ("c", 251.), ("b", 504.)]),
    ] {
        tree.update(root, scene(&order)).unwrap();
        frames(&mut tree);
        assert_eq!(visible(&tree, &order), expected);
        assert_eq!(tree.element_with_key(&key.into()), Some(first));
        assert_eq!(tree.render_id(first), render);
    }
    tree.update(root, scene(&["a", "b"])).unwrap();
    frames(&mut tree);
    assert_eq!(visible(&tree, &["a", "b", "c"]), [("a", 0.), ("b", 251.)]);
    assert!(tree.element_with_key(&key.into()).is_none());
    tree.update(root, scene(&["a", "c", "b"])).unwrap();
    frames(&mut tree);
    let returned = tree.element_with_key(&key.into()).unwrap();
    assert_ne!(returned, first);
    assert_eq!(
        visible(&tree, &["a", "b", "c"]),
        [("a", 0.), ("c", 251.), ("b", 504.)]
    );
    tree.verify_invariants().unwrap();
}

fn clipped(by_list: bool, extent: f32, offset: f32) -> (f32, bool) {
    let pos = ScrollController::new().with_initial_scroll_offset(offset);
    let scene = if by_list {
        viewport(SliverList::list([row("a", extent)]), &pos)
    } else {
        viewport(SliverToBoxAdapter::new(row("a", extent)), &pos)
    };
    let mut tree = WidgetTree::new();
    tree.mount(scene).unwrap();
    frames(&mut tree);
    (pos.offset(), tree.paint().commands().iter().any(|command| {
        matches!(command, PaintCommand::PushClip { rect } if rect.origin == Offset::ZERO && rect.size == VIEW)
    }))
}

#[test]
fn viewport_clip_is_installed_for_overflow_of_single_adapters_and_lists() {
    for list in [false, true] {
        assert_eq!(clipped(list, 400., 0.), (0., false));
        assert_eq!(clipped(list, 4000., 100.), (100., true));
        assert_eq!(clipped(list, 4000., 0.), (0., true));
        assert_eq!(clipped(list, 400., 100.), (0., false));
    }
}
