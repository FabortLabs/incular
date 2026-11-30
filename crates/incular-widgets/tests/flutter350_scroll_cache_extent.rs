use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Offset, Rect, Size};
use incular_widgets::{
    CustomScrollView, Directionality, GridView, ListView, ScrollCacheExtent, SizedBox, Sliver,
    SliverChildListDelegate, SliverGridDelegate, SliverList, Widget,
    internal::{ElementId, Key, RenderKind, WidgetTree},
};

const WINDOW: Size = Size {
    width: 800.,
    height: 600.,
};

fn mount(widget: impl Into<Widget>) -> (WidgetTree, ElementId) {
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(Directionality::new(TextDirection::Ltr, widget).into())
        .unwrap();
    tree.layout(Constraints::tight(WINDOW)).unwrap();
    (tree, root)
}

fn viewport(tree: &WidgetTree, id: ElementId) -> Option<ElementId> {
    if matches!(
        tree.render_id(id)
            .and_then(|render| tree.render_object_kind(render)),
        Some(RenderKind::SliverViewport { .. })
    ) {
        return Some(id);
    }
    tree.children(id)?
        .iter()
        .find_map(|&child| viewport(tree, child))
}

fn key(index: usize) -> Key {
    Key::Value(10_000 + index as u64)
}

fn row(index: usize) -> Widget {
    Widget::box_(Size::new(800., 100.), Color::WHITE).with_key(key(index))
}

fn rows(count: usize) -> Vec<Widget> {
    (0..count).map(row).collect()
}

fn check_cache(
    constructor: &str,
    view: impl Into<Widget>,
    setting: ScrollCacheExtent,
    last_cached: usize,
) {
    let (tree, root) = mount(view);
    let id = viewport(&tree, root).expect("mounted scroll viewport");
    let render = tree.render_id(id).unwrap();
    let Some(RenderKind::SliverViewport { config }) = tree.render_object_kind(render) else {
        unreachable!();
    };
    assert_eq!(config.scroll_cache_extent(), setting, "{constructor}");
    let allowed = setting.resolve(WINDOW.height);
    assert_eq!(
        tree.viewport_semantics_cache_clip(id),
        Some(Rect::from_origin_size(
            Offset::new(0., -allowed),
            Size::new(800., 600. + 2. * allowed)
        )),
        "{constructor}"
    );
    assert!(
        tree.element_with_key(&key(0)).is_some(),
        "{constructor} must retain visible row"
    );
    assert!(
        tree.element_with_key(&key(last_cached)).is_some(),
        "{constructor} materializes its cache"
    );
    assert!(
        tree.element_with_key(&key(last_cached + 1)).is_none(),
        "{constructor} does not materialize beyond its cache"
    );
}

#[test]
fn custom_and_list_constructors_use_the_same_typed_extent_in_the_retained_viewport() {
    let setting = ScrollCacheExtent::viewport(1.);
    let children: [Box<dyn Sliver>; 1] = [Box::new(SliverList::builder(20, row))];
    for (label, view) in [
        (
            "custom scroll",
            Widget::from(CustomScrollView::new(children).scroll_cache_extent(setting)),
        ),
        (
            "static list",
            Widget::from(ListView::new(rows(20)).scroll_cache_extent(setting)),
        ),
        (
            "lazy list",
            Widget::from(
                ListView::builder(20, row)
                    .item_extent(100.)
                    .scroll_cache_extent(setting),
            ),
        ),
        (
            "separated list",
            Widget::from(
                ListView::separated(20, row, |_| SizedBox::shrink()).scroll_cache_extent(setting),
            ),
        ),
        (
            "delegated list",
            Widget::from(
                ListView::custom(SliverChildListDelegate::new(rows(20)))
                    .scroll_cache_extent(setting),
            ),
        ),
    ] {
        check_cache(label, view, setting, 11);
    }
}

#[test]
fn all_grid_constructors_push_the_typed_extent_to_layout() {
    let setting = ScrollCacheExtent::viewport(1.);
    let layout = SliverGridDelegate::fixed_cross_axis_count(1);
    for (label, view, last) in [
        ("grid", GridView::new(layout.clone(), rows(20)), 11),
        (
            "grid builder",
            GridView::builder(20, layout.clone(), row),
            11,
        ),
        (
            "grid delegate",
            GridView::custom(layout, SliverChildListDelegate::new(rows(20))),
            11,
        ),
        ("grid count", GridView::count(1, rows(20)), 11),
        ("grid extent", GridView::extent(100., rows(160)), 95),
    ] {
        check_cache(
            label,
            view.main_axis_extent(100.).scroll_cache_extent(setting),
            setting,
            last,
        );
    }
}

#[test]
fn viewport_relative_cache_in_an_unbounded_shrink_wrap_keeps_both_text_endpoints() {
    use incular_widgets::{SingleChildScrollView, Text};
    let short = ListView::builder(20, |index| {
        Widget::from(Text::new(index.to_string())).with_key(key(index))
    })
    .shrink_wrap(true)
    .scroll_cache_extent(ScrollCacheExtent::viewport(0.5));
    let (tree, _) = mount(SingleChildScrollView::new(short));
    let bounds = |index| {
        let element = tree.element_with_key(&key(index)).unwrap();
        tree.element_bounds(element).unwrap()
    };
    assert!(bounds(0).origin.y.is_finite());
    assert!(bounds(19).origin.y > bounds(0).origin.y);
    assert!(bounds(19).origin.y + bounds(19).size.height <= WINDOW.height);
}

#[test]
fn retained_numeric_cache_getters_keep_the_original_units() {
    use incular_widgets::CacheExtentStyle;
    for (setting, value, style) in [
        (
            ScrollCacheExtent::pixels(100.),
            100.,
            CacheExtentStyle::Pixels,
        ),
        (
            ScrollCacheExtent::viewport(2.),
            2.,
            CacheExtentStyle::Viewport,
        ),
    ] {
        let (tree, root) = mount(
            CustomScrollView::new(std::iter::empty::<Box<dyn Sliver>>())
                .scroll_cache_extent(setting),
        );
        let port = viewport(&tree, root).unwrap();
        let Some(RenderKind::SliverViewport { config }) =
            tree.render_object_kind(tree.render_id(port).unwrap())
        else {
            unreachable!();
        };
        assert_eq!(config.scroll_cache_extent(), setting);
        assert_eq!(config.cache_extent(), value);
        assert_eq!(config.cache_extent_style(), style);
    }

    let old = ListView::typed_builder()
        .children(rows(20))
        .cache_extent(100.)
        .build();
    assert_eq!(
        old.effective_scroll_cache_extent(),
        ScrollCacheExtent::pixels(100.)
    );
    check_cache(
        "legacy numeric typed builder",
        old,
        ScrollCacheExtent::pixels(100.),
        6,
    );
}

#[test]
fn cached_list_rows_have_hidden_semantics_and_stop_at_the_exact_boundary() {
    use incular_widgets::Text;

    for (cache, last) in [
        (ScrollCacheExtent::pixels(100.), 6),
        (ScrollCacheExtent::viewport(2.), 17),
    ] {
        let list = ListView::builder(20, |index| {
            Widget::from(
                SizedBox::new()
                    .height(100.)
                    .child(Text::new(format!("Item {index}"))),
            )
            .with_key(key(index))
        })
        .scroll_cache_extent(cache);
        let (mut tree, _) = mount(list);
        let _ = tree.update_semantics();
        let nodes = tree.semantics();
        let hidden = |i| {
            let label = format!("Item {i}");
            nodes.iter().find_map(|(_, node)| {
                (node.label.as_deref() == Some(label.as_str())).then_some(node.state.hidden)
            })
        };
        assert!(tree.element_with_key(&key(0)).is_some());
        assert_eq!(hidden(0), Some(false));
        assert_eq!(hidden(5), Some(false));
        assert_eq!(hidden(6), Some(true));
        assert_eq!(hidden(last), Some(true));
        assert!(tree.element_with_key(&key(last)).is_some());
        assert!(tree.element_with_key(&key(last + 1)).is_none());
        assert_eq!(hidden(last + 1), None);
    }
}
