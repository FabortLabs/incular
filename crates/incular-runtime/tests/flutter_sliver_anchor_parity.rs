//! Flutter 3.50.0 center/anchor scroll metrics regression. The variable-list
//! oracle is the paired `slivers__viewport_center__anchor` capture documented
//! in audits/flutter-3.50.0-parity/frame-rechecks-batch9.md.

use std::time::{Duration, Instant};

use incular_config::Constraints;
use incular_core::Size;
use incular_runtime::Runtime;
use incular_widgets::{
    CustomScrollView, Directionality, ScrollController, SizedBox, Sliver, SliverFixedExtentList,
    SliverList, SliverToBoxAdapter, TextDirection, Widget, internal::Key,
};

const CENTER: u64 = 1;
const VIEWPORT: Size = Size {
    width: 800.,
    height: 600.,
};
const FRAME: Duration = Duration::from_millis(16);

fn centered_scroll_view(before: Box<dyn Sliver>) -> (Runtime, ScrollController) {
    let controller = ScrollController::new();
    let slivers: Vec<Box<dyn Sliver>> = vec![
        before,
        Box::new(SliverToBoxAdapter::new(
            Widget::from(SizedBox::new().height(80.)).with_key(CENTER),
        )),
        Box::new(SliverFixedExtentList::new(10, 50., |_| {
            SizedBox::new().height(50.)
        })),
    ];
    let view = CustomScrollView::new(slivers)
        .controller(controller.clone())
        .center(1)
        .anchor(0.25);
    let runtime =
        Runtime::new(Directionality::new(TextDirection::Ltr, view).into()).expect("runtime");
    (runtime, controller)
}

#[test]
fn viewport_center_anchor_estimates_reverse_lazy_list_from_current_layout() {
    let before = SliverList::builder(12, |index| {
        SizedBox::new().height(if index % 2 == 0 { 30. } else { 45. })
    });
    let (mut runtime, controller) = centered_scroll_view(Box::new(before));
    let start = Instant::now();
    let jumps = [None, Some(-200.), None, Some(240.), None];
    let actual: [_; 5] = std::array::from_fn(|frame| {
        if let Some(offset) = jumps[frame] {
            controller.jump_to(offset);
        }
        runtime
            .run_frame_at(Constraints::tight(VIEWPORT), start + FRAME * frame as u32)
            .expect("scroll frame");
        (controller.min_offset(), controller.max_offset())
    });

    // At mount Flutter sees 11 rows totaling 405 and estimates one more at
    // their mean. At -200 it sees all twelve (450). After the positive jump
    // only five totaling 180 remain, and Flutter estimates seven more at 36.
    // The center/anchor shift adds 150 to each negated reverse extent.
    let expected_min = [150. - (405. + 405. / 11.), -300., -300., -282., -282.];
    assert!(
        actual
            .iter()
            .zip(expected_min)
            .all(|(&(min, max), expected)| { (min - expected).abs() < 0.001 && max == 130. }),
        "observed (min, max) per frame: {actual:?}; expected min {expected_min:?} and max 130",
    );
}

#[test]
fn viewport_center_anchor_fixed_extent_control_has_stable_range() {
    let before = SliverFixedExtentList::new(12, 37.5, |_| SizedBox::new().height(37.5));
    let (mut runtime, controller) = centered_scroll_view(Box::new(before));
    let start = Instant::now();
    for (frame, offset) in [0., -200., 100., -300., 130.].into_iter().enumerate() {
        if frame != 0 {
            controller.jump_to(offset);
        }
        runtime
            .run_frame_at(Constraints::tight(VIEWPORT), start + FRAME * frame as u32)
            .expect("scroll frame");
        assert_eq!(
            (
                controller.min_offset(),
                controller.offset(),
                controller.max_offset()
            ),
            (-300., offset, 130.),
        );
        let tree = runtime.tree();
        let center = tree
            .element_with_key(&Key::from(CENTER))
            .and_then(|element| tree.element_bounds(element))
            .expect("center sliver geometry");
        assert_eq!(center.origin.y, 150. - offset);
    }
}

#[test]
fn lazy_sliver_before_center_has_its_own_open_leading_range() {
    use incular_core::{Offset, Rect};
    use incular_scroll::{ScrollbarStyle, scrollbar_geometry};
    use incular_semantics::{SemanticAction, SemanticActionKind};
    use incular_widgets::SliverChildBuilderDelegate;

    let scroll = ScrollController::new();
    let delegate = SliverChildBuilderDelegate::new(|index| {
        (index < 8).then(|| Widget::from(SizedBox::new()).with_key(index as u64))
    });
    let slivers = vec![
        Box::new(SliverFixedExtentList::delegate(40., delegate)) as Box<dyn Sliver>,
        Box::new(SliverToBoxAdapter::new(SizedBox::new().height(160.))),
    ];
    let view = CustomScrollView::new(slivers)
        .controller(scroll.clone())
        .center(1)
        .cache_extent(20.);
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, view).into()).unwrap();
    let size = Size::new(200., 100.);
    let viewport = Constraints::tight(size);
    let thumb_visible = || scrollbar_geometry(size, &scroll, ScrollbarStyle::default()).visible;

    runtime.tree_mut().set_semantics_enabled(true);
    runtime.run_frame(viewport).unwrap();
    assert_eq!(scroll.metrics().min_scroll_extent, f32::NEG_INFINITY);
    assert_eq!(scroll.metrics().max_scroll_extent, 60.);
    assert_eq!(scroll.offset(), 0.);
    assert!(!thumb_visible());
    let scroll_semantics = |runtime: &Runtime, minimum, offset, down| {
        let mut scroll_nodes = runtime
            .tree()
            .semantics()
            .iter()
            .filter_map(|(id, node)| node.state.scroll_metrics.map(|m| (id, node, m)));
        let (id, node, metrics) = scroll_nodes.next().expect("scroll semantics");
        assert!(scroll_nodes.next().is_none());
        assert!(node.state.has_implicit_scrolling);
        assert_eq!(
            (metrics.minimum, metrics.maximum, metrics.offset),
            (minimum, 60., offset)
        );
        assert!(node.actions.contains(&SemanticActionKind::ScrollToOffset));
        assert!(node.actions.contains(&SemanticActionKind::ScrollUp));
        assert_eq!(node.actions.contains(&SemanticActionKind::ScrollDown), down);
        id
    };
    let semantic_id = scroll_semantics(&runtime, f64::NEG_INFINITY, 0., true);

    let semantic_jump =
        |runtime: &mut Runtime, y| {
            assert!(runtime.dispatch_semantic_action(
                semantic_id,
                SemanticAction::ScrollToOffset { x: 999., y },
            ));
        };
    semantic_jump(&mut runtime, -315.);
    runtime.run_frame(viewport).unwrap();
    assert_eq!(scroll.metrics().min_scroll_extent, -320.);
    assert_eq!(scroll.metrics().max_scroll_extent, 60.);
    assert_eq!(scroll.offset(), -315.);
    assert!(thumb_visible());
    let tree = runtime.tree();
    let row = tree.element_with_key(&7_u64.into()).unwrap();
    assert_eq!(
        tree.element_bounds(row),
        Some(Rect::from_origin_size(
            Offset::new(0., -5.),
            Size::new(200., 40.)
        ))
    );
    assert_eq!(scroll_semantics(&runtime, -320., -315., true), semantic_id);

    semantic_jump(&mut runtime, -320.);
    runtime.run_frame(viewport).unwrap();
    assert_eq!(scroll_semantics(&runtime, -320., -320., false), semantic_id);
}

#[test]
fn both_lazy_ranges_around_a_reversed_horizontal_center() {
    use incular_config::Axis;
    use incular_core::{Color, Offset, Rect};
    use incular_widgets::SliverChildBuilderDelegate;
    use std::{cell::RefCell, rc::Rc};

    let scroll = ScrollController::new();
    let leading = Rc::new(RefCell::new(Vec::new()));
    let trailing = Rc::new(RefCell::new(Vec::new()));
    let lane = |prefix, limit, calls| {
        let log: Rc<RefCell<Vec<usize>>> = calls;
        SliverFixedExtentList::delegate(
            40.,
            SliverChildBuilderDelegate::new(move |index| {
                log.borrow_mut().push(index);
                (index < limit).then(|| {
                    Widget::box_(Size::new(40., 200.), Color::WHITE)
                        .with_key(format!("{prefix} {index}").as_str())
                })
            }),
        )
    };
    let slivers = vec![
        Box::new(lane("leading", 8, leading.clone())) as Box<dyn Sliver>,
        Box::new(lane("trailing", 5, trailing.clone())),
    ];
    let view = CustomScrollView::new(slivers)
        .controller(scroll.clone())
        .scroll_direction(Axis::Horizontal)
        .center(1)
        .cache_extent(20.);
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Rtl, view).into()).unwrap();
    let viewport = Constraints::tight(Size::new(100., 200.));

    for (offset, min, max, key, x) in [
        (None, f32::NEG_INFINITY, f32::INFINITY, "trailing 0", 60.),
        (Some(-315.), -320., f32::INFINITY, "leading 7", 65.),
        (Some(85.), -320., 100., "trailing 4", -15.),
        (Some(0.), -320., 100., "trailing 0", 60.),
        (Some(-315.), -320., 100., "leading 7", 65.),
    ] {
        if let Some(offset) = offset {
            assert!(scroll.jump_to(offset));
        }
        runtime.run_frame(viewport).unwrap();
        let m = scroll.metrics();
        assert_eq!(
            (m.min_scroll_extent, m.max_scroll_extent, m.pixels),
            (min, max, offset.unwrap_or(0.))
        );
        let tree = runtime.tree();
        let item = tree.element_with_key(&key.into()).unwrap();
        assert_eq!(
            tree.element_bounds(item),
            Some(Rect::from_origin_size(
                Offset::new(x, 0.),
                Size::new(40., 200.)
            )),
            "bounds at offset {offset:?}"
        );
        let hit = tree
            .hit_test(Offset::new(x + 20., 100.))
            .and_then(|id| tree.element_for_render(id));
        assert!(
            std::iter::successors(hit, |&id| tree.parent(id)).any(|id| id == item),
            "hit {hit:?} did not reach {key} at offset {offset:?}"
        );
    }

    // Unlike the reference's estimates, an unchanged native delegate keeps
    // its measured edge when it leaves the cache. Neither end is polled twice.
    assert_eq!(
        leading.borrow().iter().filter(|&&index| index == 8).count(),
        1
    );
    assert_eq!(
        trailing
            .borrow()
            .iter()
            .filter(|&&index| index == 5)
            .count(),
        1
    );
}
