//! Flutter 3.50 SliverPadding hit regions and unclaimed padding gaps.

use incular_config::{Axis, Constraints, EdgeInsets};
use incular_core::{Rect, Size};
use incular_scroll::ScrollController;
use incular_widgets::internal::{Key, WidgetTree};
use incular_widgets::{
    Directionality, SizedBox, Sliver, SliverPadding, SliverToBoxAdapter, Text, TextDirection,
    Viewport, Widget,
};

fn compare(axis: Axis, reverse: bool) {
    let tags = ["before", "padded", "after"];
    let row = |tag| {
        SliverToBoxAdapter::new(
            SizedBox::new()
                .width(400.)
                .height(400.)
                .child(Widget::from(Text::new(tag)).with_key(Key::from(tag))),
        )
    };
    let slivers: Vec<Box<dyn Sliver>> = vec![
        Box::new(row(tags[0])),
        Box::new(SliverPadding::new(EdgeInsets::all(30.), row(tags[1]))),
        Box::new(row(tags[2])),
    ];
    let controller = ScrollController::new();
    let size = Size::new(800., 600.);
    let view = Constraints::tight(size);
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            Directionality::new(
                TextDirection::Ltr,
                Viewport::new(slivers)
                    .axis_direction(axis)
                    .reverse(reverse)
                    .controller(controller.clone()),
            )
            .into(),
        )
        .unwrap();
    tree.layout(view).unwrap();
    assert!(controller.jump_to(350.));
    tree.layout(view).unwrap();
    tree.update_compositor(incular_core::time::Instant::now())
        .unwrap();
    assert_eq!(tree.element_bounds(root).unwrap().size, size);

    let labels = tags.map(|tag| tree.element_with_key(&Key::from(tag)).unwrap());
    let viewport_main = axis.main_extent(size);
    for (label, logical, cross, cross_extent) in [
        (labels[0], -350., 0., axis.cross_extent(size)),
        (labels[1], 80., 30., axis.cross_extent(size) - 60.),
        (labels[2], 510., 0., axis.cross_extent(size)),
    ] {
        let main = if reverse {
            viewport_main - logical - 400.
        } else {
            logical
        };
        let expected =
            Rect::from_origin_size(axis.offset(main, cross), axis.size(400., cross_extent));
        assert_eq!(tree.element_bounds(label).unwrap(), expected);
    }
    for (main, cross, expected) in [
        (10., 10., Some(labels[0])),
        (60., 10., None),
        (100., 100., Some(labels[1])),
        (490., 100., None),
        (520., 10., Some(labels[2])),
    ] {
        let main = if reverse { viewport_main - main } else { main };
        let point = axis.offset(main, cross);
        let hit = tree.pointer_hit_test(point);
        let element = hit
            .target()
            .and_then(|render| tree.element_for_render(render));
        assert_eq!(hit.target(), tree.hit_test(point));
        assert_eq!(
            element, expected,
            "{axis:?}, reverse={reverse}, point={point:?}, target={element:?}"
        );
        let path = tree.sliver_padding_hit_path(&hit);
        if expected == Some(labels[1]) {
            let [pad] = path.as_slice() else {
                panic!("the actual padded hit includes its sliver")
            };
            assert_eq!(pad.sliver_index, 1);
            assert_eq!(
                pad.padding,
                incular_widgets::SliverPaddingExtents {
                    before: 30.,
                    after: 30.
                }
            );
            assert_eq!(
                tree.sliver_padding_extents(pad.viewport, 1),
                Some(pad.padding)
            );
        } else {
            assert!(
                path.is_empty(),
                "an unpadded sibling or gap includes no padding"
            );
        }
    }
}

#[test]
fn downwards_padding_hit_regions() {
    compare(Axis::Vertical, false);
}
#[test]
fn upwards_padding_hit_regions() {
    compare(Axis::Vertical, true);
}
#[test]
fn rightwards_padding_hit_regions() {
    compare(Axis::Horizontal, false);
}
#[test]
fn leftwards_padding_hit_regions() {
    compare(Axis::Horizontal, true);
}

#[test]
fn higher_level_scroll_view_still_accepts_hits_when_its_sliver_has_no_child() {
    use incular_widgets::CustomScrollView;

    let slivers: Vec<Box<dyn Sliver>> = vec![Box::new(SliverPadding::empty(EdgeInsets::all(30.)))];
    let mut tree = WidgetTree::new();
    let root = tree.mount(CustomScrollView::new(slivers).into()).unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    assert_eq!(
        tree.hit_test(Axis::Vertical.offset(20., 20.)),
        tree.render_id(root)
    );
}

#[test]
fn nested_padding_keeps_only_the_hit_branch_in_leaf_to_root_order() {
    use incular_widgets::{SliverClipRect, SliverMainAxisGroup, SliverPaddingExtents};

    let keyed = |name| {
        SliverToBoxAdapter::new(
            SizedBox::new()
                .height(50.)
                .child(Widget::from(Text::new(name)).with_key(Key::from(name))),
        )
    };
    let slivers: Vec<Box<dyn Sliver>> = vec![Box::new(SliverPadding::new(
        EdgeInsets::only(0., 20., 0., 3.),
        SliverMainAxisGroup::new([
            Box::new(keyed("plain")) as Box<dyn Sliver>,
            Box::new(SliverClipRect::new(SliverPadding::new(
                EdgeInsets::only(0., 7., 0., 9.),
                keyed("nested"),
            ))),
        ]),
    ))];
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, Viewport::new(slivers)).into())
        .unwrap();
    tree.layout(Constraints::tight(Size::new(160., 160.)))
        .unwrap();
    let plain = tree.element_with_key(&Key::from("plain")).unwrap();
    let nested = tree.element_with_key(&Key::from("nested")).unwrap();
    for (target, expected) in [
        (
            plain,
            vec![SliverPaddingExtents {
                before: 20.,
                after: 3.,
            }],
        ),
        (
            nested,
            vec![
                SliverPaddingExtents {
                    before: 7.,
                    after: 9.,
                },
                SliverPaddingExtents {
                    before: 20.,
                    after: 3.,
                },
            ],
        ),
    ] {
        let point =
            tree.element_bounds(target).unwrap().origin + incular_core::Offset::new(10., 8.);
        let hit = tree.pointer_hit_test(point);
        assert_eq!(hit.target(), tree.render_id(target));
        let paths = tree.sliver_padding_hit_path(&hit);
        assert!(paths.iter().all(|entry| entry.sliver_index == 0));
        assert_eq!(
            paths.iter().map(|entry| entry.padding).collect::<Vec<_>>(),
            expected
        );
    }
    let gap = tree.pointer_hit_test(incular_core::Offset::new(10., 72.));
    assert!(gap.target().is_none());
    assert!(tree.sliver_padding_hit_path(&gap).is_empty());
}
