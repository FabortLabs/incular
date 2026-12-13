//! Edge cases in Flutter 3.50.0's neutral cross-axis sliver group.
use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, FlutterError, Offset, Rect, Size, time::Instant};
use incular_rendering::{Canvas, DisplayList, PaintCommand};
use incular_scroll::ScrollController;
use incular_widgets::{
    CustomPaint, CustomPainter, CustomScrollView, Directionality, SizedBox, Sliver,
    SliverConstrainedCrossAxis, SliverCrossAxisExpanded, SliverCrossAxisGroup,
    SliverFixedExtentList, SliverToBoxAdapter, Widget, internal::WidgetTree,
};

const SIZE: Size = Size {
    width: 300.,
    height: 600.,
};

fn scene(sliver: impl Sliver + 'static, controller: ScrollController) -> Widget {
    Directionality::new(
        TextDirection::Ltr,
        CustomScrollView::new([Box::new(sliver) as Box<dyn Sliver>]).controller(controller),
    )
    .into()
}

fn report(sliver: impl Sliver + 'static, size: Size) -> Vec<String> {
    let errors = Rc::new(RefCell::new(Vec::new()));
    FlutterError::with_error_handler(
        {
            let errors = errors.clone();
            move |details| {
                errors
                    .borrow_mut()
                    .push(details.summary().as_str().to_owned())
            }
        },
        || {
            let mut tree = WidgetTree::new();
            tree.mount(scene(sliver, ScrollController::new())).unwrap();
            tree.layout(Constraints::tight(size)).unwrap();
            tree.verify_invariants().unwrap();
        },
    );
    errors.take()
}

fn lane(height: f32) -> SliverFixedExtentList {
    SliverFixedExtentList::new(20, height, move |_| SizedBox::new().height(height))
}

const OUT_OF_EXTENT: &str =
    "SliverCrossAxisGroup ran out of extent before child could be laid out.";

#[test]
#[cfg(debug_assertions)]
fn layout_reports_when_fixed_lanes_leave_no_width_for_a_second_fixed_lane() {
    let fixed = |width, height| {
        Box::new(SliverConstrainedCrossAxis::new(width, lane(height))) as Box<dyn Sliver>
    };
    let group = SliverCrossAxisGroup::new([fixed(400., 300.), fixed(200., 200.)]);
    assert_eq!(report(group, SIZE), [OUT_OF_EXTENT]);
}

#[test]
#[cfg(debug_assertions)]
fn layout_reports_when_fixed_lanes_leave_no_width_for_a_flex_lane() {
    let fixed = |width, height| {
        Box::new(SliverConstrainedCrossAxis::new(width, lane(height))) as Box<dyn Sliver>
    };
    let flex = Box::new(lane(200.)) as Box<dyn Sliver>;
    let group = SliverCrossAxisGroup::new([fixed(200., 300.), fixed(100., 200.), flex]);
    assert_eq!(report(group, SIZE), [OUT_OF_EXTENT]);
}

#[test]
#[cfg(debug_assertions)]
fn lowering_a_constrained_sliver_reports_negative_and_nan_limits() {
    const INVALID: &str = "SliverConstrainedCrossAxis maxExtent must be nonnegative.";
    for limit in [-1., f32::NAN, f32::NEG_INFINITY] {
        assert_eq!(
            report(SliverConstrainedCrossAxis::new(limit, lane(18.)), SIZE),
            [INVALID]
        );
        assert_eq!(
            report(
                SliverConstrainedCrossAxis::builder()
                    .sliver(lane(18.))
                    .max_extent(limit)
                    .build(),
                SIZE,
            ),
            [INVALID]
        );
    }
}

#[test]
fn zero_and_infinite_cross_axis_limits_resolve_against_the_viewport() {
    for (limit, width) in [(0., 0.), (125., 125.), (f32::INFINITY, 800.)] {
        let child = Widget::from(SizedBox::new().height(18.)).with_key("lane child");
        let sliver = SliverConstrainedCrossAxis::new(limit, SliverToBoxAdapter::new(child));
        let mut tree = WidgetTree::new();
        tree.mount(scene(sliver, ScrollController::new())).unwrap();
        tree.layout(Constraints::tight(Size::new(800., 600.)))
            .unwrap();
        let child = tree.element_with_key(&"lane child".into()).unwrap();
        assert_eq!(
            tree.element_bounds(child).unwrap().size,
            Size::new(width, 18.)
        );
        tree.verify_invariants().unwrap();
    }
}

#[test]
fn a_cross_axis_group_still_accepts_a_zero_width_viewport() {
    let child = Box::new(lane(200.)) as Box<dyn Sliver>;
    assert!(report(SliverCrossAxisGroup::new([child]), Size::new(0., 600.)).is_empty());
}

#[test]
#[cfg(debug_assertions)]
fn an_expanded_sliver_reports_a_missing_direct_cross_axis_owner() {
    use incular_config::EdgeInsets;
    use incular_widgets::{Center, SliverPadding, Text};

    const MISSING_OWNER: &str =
        "SliverCrossAxisExpanded requires renderObject.parent is RenderSliverCrossAxisGroup.";
    let expanded =
        || SliverCrossAxisExpanded::new(2, SliverToBoxAdapter::new(Text::new("Hello World")));

    let errors = Rc::new(RefCell::new(Vec::new()));
    FlutterError::with_error_handler(
        {
            let errors = errors.clone();
            move |details| {
                errors
                    .borrow_mut()
                    .push(details.summary().as_str().to_owned())
            }
        },
        || {
            let view = CustomScrollView::new([Box::new(expanded()) as Box<dyn Sliver>]);
            let root = Directionality::new(TextDirection::Ltr, Center::new(view));
            let mut tree = WidgetTree::new();
            tree.mount(root.into()).unwrap();
            tree.layout(Constraints::tight(Size::new(800., 600.)))
                .unwrap();
            tree.verify_invariants().unwrap();
        },
    );
    assert_eq!(errors.take(), [MISSING_OWNER]);

    // A real intermediate render owner cannot authorize the inner sliver
    // just because it eventually sits under a cross-axis group.
    let padded: Box<dyn Sliver> = Box::new(SliverPadding::new(EdgeInsets::ZERO, expanded()));
    assert_eq!(
        report(SliverCrossAxisGroup::new([padded]), SIZE),
        [MISSING_OWNER]
    );
}

#[test]
#[cfg(debug_assertions)]
fn an_expanded_sliver_rejects_zero_flex_in_both_constructors() {
    let leaf = || SliverToBoxAdapter::new(SizedBox::new().height(18.));
    assert!(std::panic::catch_unwind(|| SliverCrossAxisExpanded::new(0, leaf())).is_err());
    assert!(
        std::panic::catch_unwind(|| {
            SliverCrossAxisExpanded::builder()
                .sliver(leaf())
                .flex(0)
                .build()
        })
        .is_err()
    );
    assert_eq!(
        SliverCrossAxisExpanded::new(1, leaf()).cross_axis_flex(),
        Some(1)
    );
    assert_eq!(
        SliverCrossAxisExpanded::builder()
            .sliver(leaf())
            .flex(2)
            .build()
            .cross_axis_flex(),
        Some(2)
    );
}

#[test]
fn an_expanded_leaf_with_a_transparent_sliver_key_retains_its_flex() {
    let expanded = SliverCrossAxisExpanded::new(
        2,
        SliverToBoxAdapter::new(
            Widget::from(SizedBox::new().height(18.)).with_key("grouped sliver"),
        ),
    )
    .with_key("sliver descriptor");
    let group =
        SliverCrossAxisGroup::new([Box::new(expanded) as Box<dyn Sliver>, Box::new(lane(18.))]);
    let mut tree = WidgetTree::new();
    let errors = Rc::new(RefCell::new(Vec::new()));
    FlutterError::with_error_handler(
        {
            let errors = errors.clone();
            move |details| {
                errors
                    .borrow_mut()
                    .push(details.summary().as_str().to_owned())
            }
        },
        || {
            tree.mount(scene(group, ScrollController::new())).unwrap();
            tree.layout(Constraints::tight(SIZE)).unwrap();
        },
    );
    assert!(errors.borrow().is_empty());
    let child = tree.element_with_key(&"grouped sliver".into()).unwrap();
    assert_eq!(
        tree.element_bounds(child).unwrap().size,
        Size::new(200., 18.)
    );
    tree.verify_invariants().unwrap();
}

struct CountPaint(usize, Rc<RefCell<Vec<usize>>>);

impl CustomPainter for CountPaint {
    fn paint(&self, size: Size) -> DisplayList {
        self.1.borrow_mut().push(self.0);
        let mut canvas = Canvas::default();
        canvas.rect(
            Rect::from_origin_size(Offset::ZERO, size),
            Color::rgba(255, 255, self.0 as u8, 255),
        );
        canvas.finish()
    }

    fn should_repaint(&self, _: &Self) -> bool {
        false
    }
}

#[test]
fn scrolling_a_cross_axis_group_paints_only_lanes_with_positive_visible_extent() {
    let trace = Rc::new(RefCell::new(Vec::new()));
    let group = SliverCrossAxisGroup::new([1000., 400., 500., 300.].into_iter().enumerate().map(
        |(i, height)| {
            let child =
                CustomPaint::from_painter(Size::new(75., height), CountPaint(i, trace.clone()));
            Box::new(SliverToBoxAdapter::new(child)) as Box<dyn Sliver>
        },
    ));
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    tree.mount(scene(group, controller.clone())).unwrap();
    let now = Instant::now();
    let frame = |tree: &mut WidgetTree, ms| {
        tree.update_compositor(now + Duration::from_millis(ms))
            .unwrap();
        tree.layout(Constraints::tight(SIZE)).unwrap();
        tree.paint()
    };
    let painted = |list: DisplayList| {
        list.expanded()
            .commands()
            .iter()
            .filter_map(|command| {
                let PaintCommand::Rect { color, .. } = command else {
                    return None;
                };
                (0..4).find(|&index| *color == Color::rgba(255, 255, index, 255))
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(painted(frame(&mut tree, 0)), [0, 1, 2, 3]);
    assert_eq!(trace.take(), [0, 1, 2, 3]);
    assert!(controller.jump_to(400.));
    let tail = painted(frame(&mut tree, 16));
    assert_eq!(controller.offset(), 400.);
    assert_eq!(
        tail,
        [0, 2],
        "the lane ending exactly at scroll offset is invisible"
    );
    assert!(trace.take().into_iter().all(|lane| [0, 2].contains(&lane)));
}

#[test]
#[cfg(debug_assertions)]
fn widening_reinstates_lanes_and_a_later_exhaustion_gets_a_new_report() {
    let errors = Rc::new(RefCell::new(Vec::new()));
    FlutterError::with_error_handler(
        {
            let errors = errors.clone();
            move |details| {
                errors
                    .borrow_mut()
                    .push(details.summary().as_str().to_owned())
            }
        },
        || {
            let fixed = |width| {
                Box::new(SliverConstrainedCrossAxis::new(width, lane(200.))) as Box<dyn Sliver>
            };
            let leaf = Widget::from(SizedBox::new().height(180.)).with_key("flex lane");
            let flex = Box::new(SliverToBoxAdapter::new(leaf)) as Box<dyn Sliver>;
            let group = SliverCrossAxisGroup::new([fixed(200.), fixed(100.), flex]);
            let mut tree = WidgetTree::new();
            tree.mount(scene(group, ScrollController::new())).unwrap();
            let narrow = Constraints::tight(SIZE);
            for _ in 0..2 {
                tree.layout(narrow).unwrap();
            }
            assert_eq!(*errors.borrow(), [OUT_OF_EXTENT]);
            assert!(tree.element_with_key(&"flex lane".into()).is_none());

            tree.layout(Constraints::tight(Size::new(350., 600.)))
                .unwrap();
            let child = tree.element_with_key(&"flex lane".into()).unwrap();
            let bounds = tree.element_bounds(child).unwrap();
            assert_eq!(
                bounds,
                Rect::from_origin_size(Offset::new(300., 0.), Size::new(50., 180.))
            );
            assert_eq!(*errors.borrow(), [OUT_OF_EXTENT]);

            tree.layout(narrow).unwrap();
            assert_eq!(*errors.borrow(), [OUT_OF_EXTENT, OUT_OF_EXTENT]);
            assert!(tree.element_with_key(&"flex lane".into()).is_none());
            tree.verify_invariants().unwrap();
        },
    );
}
