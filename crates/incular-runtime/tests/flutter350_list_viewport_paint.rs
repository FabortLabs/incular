//! Paint-window comparisons with Flutter's list_view_viewporting_test.dart.
use incular_config::{Axis, Constraints, TextDirection};
use incular_core::{Color, Size};
use incular_rendering::{DisplayList, PaintCommand};
use incular_runtime::Runtime;
use incular_widgets::{
    Center, CustomScrollView, Directionality, ListView, ScrollController, SizedBox, Sliver,
    SliverList, SliverToBoxAdapter, Text, Widget,
};

fn frame(direction: TextDirection, child: impl Into<Widget>) -> (Runtime, DisplayList) {
    let scene = Directionality::new(direction, child);
    let mut runtime = Runtime::new(scene.into()).unwrap();
    let paint = runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap()
        .0;
    (runtime, paint)
}

fn paragraphs(paint: &DisplayList) -> usize {
    // These single-style, single-line Latin fixtures paint one run per paragraph.
    paint
        .expanded().commands()
        .iter()
        .filter(|command| matches!(command, PaintCommand::GlyphRun { run, .. } if !run.glyphs.is_empty()))
        .count()
}

#[test]
fn cached_children_outside_a_short_viewport_do_not_paint() {
    let controller = ScrollController::new().with_initial_scroll_offset(300.);
    let rows = [140., 160., 90., 110., 80., 70.]
        .into_iter()
        .enumerate()
        .map(|(i, height)| {
            Widget::from(SizedBox::new().height(height).child(Text::new("test"))).with_key(i as u64)
        });
    let list = ListView::new(rows)
        .cache_extent(500.)
        .controller(controller.clone());
    let (runtime, paint) = frame(
        TextDirection::Ltr,
        Center::new(SizedBox::new().height(200.).child(list)),
    );
    for i in 0_u64..6 {
        assert!(
            runtime.tree().element_with_key(&i.into()).is_some(),
            "tile {i} is cached"
        );
    }
    assert_eq!(controller.offset(), 300.);
    assert_eq!(paragraphs(&paint), 2);
}

#[test]
fn the_sliver_after_a_partly_visible_adapter_paints_ten_paragraphs() {
    let controller = ScrollController::new().with_initial_scroll_offset(120.);
    let slivers: Vec<Box<dyn Sliver>> = vec![
        Box::new(SliverToBoxAdapter::new(SizedBox::new().height(250.))),
        Box::new(SliverList::builder(100, |index| {
            Widget::from(SizedBox::new().height(40.).child(Text::new("hey"))).with_key(index as u64)
        })),
    ];
    let list = CustomScrollView::new(slivers).controller(controller.clone());
    let (runtime, paint) = frame(
        TextDirection::Ltr,
        Center::new(SizedBox::new().height(500.).child(list)),
    );
    assert_eq!(controller.offset(), 120.);
    let tree = runtime.tree();
    let first = tree.element_with_key(&0_u64.into()).unwrap();
    assert_eq!(tree.element_bounds(first).unwrap().origin.y, 180.);
    assert_eq!(paragraphs(&paint), 10);
}

#[test]
fn horizontal_rtl_list_paints_four_tiles_starting_at_the_right_edge() {
    const EVEN: Color = Color::rgba(13, 15, 17, 255);
    const ODD: Color = Color::rgba(211, 19, 23, 255);
    let list = ListView::builder(10, |i| {
        Widget::box_(Size::new(200., 200.), if i % 2 == 0 { EVEN } else { ODD }).with_key(i as u64)
    })
    .scroll_direction(Axis::Horizontal)
    .item_extent(200.)
    .padding(incular_config::EdgeInsets::ZERO);
    let (runtime, paint) = frame(TextDirection::Rtl, SizedBox::new().height(200.).child(list));
    let tree = runtime.tree();
    for (index, x) in [(0_u64, 600.), (1, 400.), (2, 200.), (3, 0.)] {
        let tile = tree.element_with_key(&index.into()).unwrap();
        assert_eq!(tree.element_bounds(tile).unwrap().origin.x, x);
    }
    for ink in [EVEN, ODD] {
        assert_eq!(
            paint
                .expanded()
                .commands()
                .iter()
                .filter(
                    |command| matches!(command, PaintCommand::Rect { color, .. } if *color == ink)
                )
                .count(),
            2
        );
    }
}
