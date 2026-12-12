//! Whole-sliver paint geometry, order, and real retained child identity.
use std::time::Instant;

use incular_config::{Axis, Constraints, TextDirection};
use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::{Brush, Decoration, DisplayList, PaintCommand};
use incular_scroll::ScrollController;
use incular_widgets::{
    BoxDecoration, CustomScrollView, DecoratedSliver, DecorationPosition, Directionality,
    GlobalKey, Sliver, SliverCrossAxisGroup, SliverMainAxisGroup, SliverToBoxAdapter, Widget,
    internal::WidgetTree,
};

const EDGE: Color = Color::rgba(10, 19, 111, 255);
const BACKGROUND: Color = Color::rgba(33, 150, 243, 255);
const CHILD: Color = Color::rgba(244, 67, 54, 255);

fn native_decoration() -> Decoration {
    Decoration {
        border: Some(incular_rendering::Border::new(1., EDGE)),
        ..Decoration::default()
    }
}

fn mounted(
    sliver: impl Sliver + 'static,
    axis: Axis,
    reversed: bool,
    controller: ScrollController,
    size: Size,
) -> WidgetTree {
    let viewport = CustomScrollView::new(vec![Box::new(sliver) as Box<dyn Sliver>])
        .scroll_direction(axis)
        .reverse(reversed)
        .controller(controller);
    let scene = Directionality::new(TextDirection::Ltr, viewport);
    let mut tree = WidgetTree::new();
    tree.mount(scene.into()).unwrap();
    tree.layout(Constraints::tight(size)).unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    tree
}

fn border_rects(list: &DisplayList) -> Vec<Rect> {
    border_rects_with_color(list, EDGE)
}

fn border_rects_with_color(list: &DisplayList, color: Color) -> Vec<Rect> {
    let mut transforms = vec![Offset::ZERO];
    let mut result = Vec::new();
    for cmd in list.expanded().commands() {
        match cmd {
            PaintCommand::PushTransform { transform } => {
                transforms
                    .push(*transforms.last().unwrap() + transform.transform_point(Offset::ZERO));
            }
            PaintCommand::PopTransform => {
                transforms.pop();
            }
            PaintCommand::Border { rrect, border } if border.color == color => {
                let half = border.width * 0.5;
                result.push(Rect::from_origin_size(
                    rrect.rect.origin + *transforms.last().unwrap() + Offset::new(half, half),
                    Size::new(
                        rrect.rect.size.width - border.width,
                        rrect.rect.size.height - border.width,
                    ),
                ));
            }
            _ => {}
        }
    }
    result
}

#[test]
fn one_full_outline_survives_scrolling_on_each_axis_and_direction() {
    for axis in [Axis::Vertical, Axis::Horizontal] {
        for reverse in [false, true] {
            let (view_size, child_size) = if axis.is_vertical() {
                (Size::new(100., 300.), Size::new(100., 500.))
            } else {
                (Size::new(300., 100.), Size::new(500., 100.))
            };
            let key = GlobalKey::new();
            let child = Widget::box_(child_size, CHILD).with_key(key);
            let sliver = DecoratedSliver::new(native_decoration(), SliverToBoxAdapter::new(child));
            let controller = ScrollController::new();
            let mut tree = mounted(sliver, axis, reverse, controller.clone(), view_size);
            let before = tree.element_with_key(&key.into()).unwrap();
            controller.jump_to(200.);
            tree.layout(Constraints::tight(view_size)).unwrap();
            tree.update_compositor(Instant::now()).unwrap();
            assert_eq!(tree.element_with_key(&key.into()), Some(before));
            assert_eq!(controller.offset(), 200.);
            let local = if reverse { 0.5 } else { -199.5 };
            let (origin, size) = if axis.is_vertical() {
                (Offset::new(0.5, local), Size::new(99., 499.))
            } else {
                (Offset::new(local, 0.5), Size::new(499., 99.))
            };
            assert_eq!(
                border_rects(&tree.paint()),
                [Rect::from_origin_size(origin, size)],
                "{axis:?}, reverse={reverse}",
            );
        }
    }
}

fn leaf() -> Box<dyn Sliver> {
    Box::new(SliverToBoxAdapter::new(Widget::box_(
        Size::new(100., 100.),
        CHILD,
    )))
}

#[test]
fn main_and_cross_axis_groups_get_one_outline_instead_of_a_border_per_child() {
    for main_axis in [true, false] {
        let decorated = if main_axis {
            DecoratedSliver::new(
                native_decoration(),
                SliverMainAxisGroup::new(vec![leaf(), leaf()]),
            )
        } else {
            DecoratedSliver::new(
                native_decoration(),
                SliverCrossAxisGroup::new(vec![leaf(), leaf()]),
            )
        };
        let controller = ScrollController::new();
        let mut tree = mounted(
            decorated,
            Axis::Vertical,
            false,
            controller,
            Size::new(300., 100.),
        );
        assert_eq!(
            border_rects(&tree.paint()),
            [Rect::from_origin_size(
                Offset::new(0.5, 0.5),
                Size::new(299., if main_axis { 199. } else { 99. })
            )]
        );
    }
}

#[test]
fn box_decoration_paints_in_front_or_behind_without_changing_the_hit_target() {
    let key = GlobalKey::new();
    let view = Size::new(100., 100.);
    let controller = ScrollController::new();
    let scene = |position| {
        let child = Widget::box_(view, CHILD).with_key(key);
        let decorated = DecoratedSliver::new_box(
            BoxDecoration::new().color(BACKGROUND),
            SliverToBoxAdapter::new(child),
        )
        .position(position);
        Widget::from(Directionality::new(
            TextDirection::Ltr,
            CustomScrollView::new(vec![Box::new(decorated) as Box<dyn Sliver>])
                .controller(controller.clone()),
        ))
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(DecorationPosition::Background)).unwrap();
    let mut retained_child = None;
    for position in [
        DecorationPosition::Background,
        DecorationPosition::Foreground,
    ] {
        if retained_child.is_some() {
            tree.update(root, scene(position)).unwrap();
        }
        tree.layout(Constraints::tight(view)).unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        let layer_order: Vec<_> = tree
            .paint()
            .expanded()
            .commands()
            .iter()
            .filter_map(|command| {
                let color = match command {
                    PaintCommand::Rect { color, .. }
                    | PaintCommand::RRect {
                        brush: Brush::Solid(color),
                        ..
                    } => *color,
                    _ => return None,
                };
                matches!(color, BACKGROUND | CHILD).then_some(color)
            })
            .collect();
        let expected = match position {
            DecorationPosition::Background => [BACKGROUND, CHILD],
            DecorationPosition::Foreground => [CHILD, BACKGROUND],
        };
        assert_eq!(layer_order, expected);
        let child = tree.element_with_key(&key.into()).unwrap();
        if let Some(previous) = retained_child {
            assert_eq!(child, previous);
        }
        retained_child = Some(child);
        let hit = tree.hit_test(Offset::new(30., 30.)).unwrap();
        assert_eq!(tree.element_for_render(hit), Some(child));
    }
}

#[test]
fn cached_decoration_enters_the_view_with_the_sliver_on_scroll() {
    let view = Size::new(100., 100.);
    let controller = ScrollController::new();
    let prefix = SliverToBoxAdapter::new(Widget::box_(Size::new(100., 150.), CHILD));
    let decorated = DecoratedSliver::new(
        native_decoration(),
        SliverToBoxAdapter::new(Widget::box_(Size::new(100., 200.), BACKGROUND)),
    );
    let viewport = CustomScrollView::new(vec![
        Box::new(prefix) as Box<dyn Sliver>,
        Box::new(decorated),
    ])
    .controller(controller.clone());
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, viewport).into())
        .unwrap();
    tree.layout(Constraints::tight(view)).unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let count = tree.diagnostics().layouts;

    controller.jump_to(60.);
    tree.update_compositor(Instant::now()).unwrap();
    assert_eq!(tree.diagnostics().layouts, count);
    assert_eq!(
        border_rects(&tree.paint()),
        [Rect::from_origin_size(
            Offset::new(0.5, 90.5),
            Size::new(99., 199.)
        )]
    );
}

#[test]
fn decorated_pinned_header_keeps_its_outline_at_the_viewport_edge() {
    let controller = ScrollController::new();
    let view = Size::new(300., 100.);
    let header = incular_widgets::internal::PinnedHeaderSliver::new(
        incular_widgets::SizedBox::new().width(300.).height(50.),
    );
    let decorated = DecoratedSliver::new(native_decoration(), header);
    let content = SliverToBoxAdapter::new(Widget::box_(Size::new(300., 1000.), CHILD));
    let viewport = CustomScrollView::new(vec![
        Box::new(decorated) as Box<dyn Sliver>,
        Box::new(content),
    ])
    .controller(controller.clone());
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, viewport).into())
        .unwrap();
    for scroll in [0., 200.] {
        if scroll > 0. {
            assert!(controller.jump_to(scroll));
        }
        tree.layout(Constraints::tight(view)).unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        let list = tree.paint();
        assert_eq!(
            border_rects(&list),
            [Rect::from_origin_size(
                Offset::new(0.5, 0.5),
                Size::new(299., 49.)
            )],
        );
        let border = list.expanded().commands().iter().position(|command| {
            matches!(command, PaintCommand::Border { border, .. } if border.color == EDGE)
        }).unwrap();
        let content = list
            .expanded()
            .commands()
            .iter()
            .position(
                |command| matches!(command, PaintCommand::Rect { color, .. } if *color == CHILD),
            )
            .unwrap();
        assert!(
            border > content,
            "the scrolling content must not cover the pinned outline"
        );
    }
}

fn mounted_stretching_header(controller: &ScrollController) -> WidgetTree {
    use incular_widgets::{
        Border, BorderSide, SliverHeaderOverscrollBehavior, SliverHeaderScrollBehavior,
    };
    let view = Size::new(300., 500.);
    let header =
        incular_widgets::internal::SliverPersistentHeader::with_delegate(0., 200., |_, _| {
            Widget::from(incular_widgets::SizedBox::new().width(300.).height(200.))
                .with_key("fixed stretch child")
        })
        .scroll_behavior(SliverHeaderScrollBehavior::Pinned)
        .overscroll_behavior(SliverHeaderOverscrollBehavior::Stretch);
    let border = BoxDecoration::new().border(Border::all(BorderSide {
        stroke_align: 0.,
        ..BorderSide::solid(EDGE, 1.)
    }));
    let decorated = DecoratedSliver::new_box(border, header);
    let content = SliverToBoxAdapter::new(Widget::box_(Size::new(300., 1000.), CHILD));
    let viewport = CustomScrollView::new(vec![
        Box::new(decorated) as Box<dyn Sliver>,
        Box::new(content),
    ])
    .physics(incular_scroll::ScrollPhysics::BOUNCING)
    .controller(controller.clone());
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, viewport).into())
        .unwrap();
    tree.layout(Constraints::tight(view)).unwrap();
    tree
}

fn assert_stretched_outline(tree: &mut WidgetTree, height: f32) {
    let view = Size::new(300., 500.);
    tree.layout(Constraints::tight(view)).unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let child = tree
        .element_with_key(&"fixed stretch child".into())
        .expect("mounted fixed-size header child");
    assert_eq!(tree.element_layout_size(child), Some(Size::new(300., 200.)));
    let mut transforms = vec![Offset::ZERO];
    let mut found = Vec::new();
    for command in tree.paint().expanded().commands() {
        match command {
            PaintCommand::PushTransform { transform } => {
                transforms
                    .push(*transforms.last().unwrap() + transform.transform_point(Offset::ZERO));
            }
            PaintCommand::PopTransform => {
                transforms.pop();
            }
            PaintCommand::StrokePath {
                path,
                brush: Brush::Solid(color),
                stroke,
            } if *color == EDGE => {
                assert_eq!(stroke.width, 1.);
                let mut bounds = path.bounds().unwrap();
                bounds.origin = bounds.origin + *transforms.last().unwrap();
                found.push(bounds);
            }
            _ => {}
        }
    }
    assert_eq!(found.len(), 1);
    let actual = found[0];
    assert!(
        actual.origin.x.abs() <= 0.03 && actual.origin.y.abs() <= 0.03,
        "{actual:?}"
    );
    assert_eq!(actual.size.width, 300.);
    assert!((actual.size.height - height).abs() <= 0.03, "{actual:?}");
}

#[test]
fn decorated_stretching_header_uses_the_current_paint_extent_without_growing_scroll_range() {
    let controller = ScrollController::new();
    let mut tree = mounted_stretching_header(&controller);
    let range = controller.max_offset();
    for (offset, height) in [(-25.1, 225.1), (0., 200.)] {
        assert!(controller.jump_to(offset));
        assert_stretched_outline(&mut tree, height);
        assert_eq!(controller.max_offset(), range);
    }
}

#[test]
fn decorated_stretching_header_receives_the_flutter_touch_drag() {
    use incular_core::{PointerDeviceKind, PointerPhase};
    use incular_gestures::PointerEvent;
    let controller = ScrollController::new();
    let mut tree = mounted_stretching_header(&controller);
    let now = Instant::now();
    tree.update_compositor(now).unwrap();
    let mut offsets = Vec::new();
    for (phase, y) in [
        (PointerPhase::Down, 250.),
        (PointerPhase::Move, 270.),
        (PointerPhase::Move, 295.),
        (PointerPhase::Up, 295.),
    ] {
        tree.dispatch_pointer_gesture_in_window(
            0,
            1,
            PointerDeviceKind::Touch,
            PointerEvent {
                pointer: 1,
                position: Offset::new(150., y),
                phase,
                time: now,
            },
        );
        offsets.push(controller.offset());
    }
    assert_eq!(offsets[0], 0.);
    assert!((offsets[1] + 3.5 / 3.).abs() <= 0.0001);
    assert!((offsets[2] + 25.079_237).abs() <= 0.0001);
    assert_eq!(offsets[3], offsets[2]);
    assert_stretched_outline(&mut tree, 200. - offsets[2]);
}

#[test]
fn infinite_max_paint_extent_stops_at_the_live_bottom_cache() {
    use incular_scroll::SliverConstraints;
    use incular_widgets::{
        SliverFixedExtentList,
        internal::{RenderSliver, SliverLayout},
    };
    use std::{cell::Cell, rc::Rc};

    struct OpenPaintExtent(SliverFixedExtentList);
    struct OpenPaintRenderer(Box<dyn RenderSliver>);
    impl Sliver for OpenPaintExtent {
        fn build(&self, controller: &ScrollController) -> Widget {
            self.0.build(controller)
        }

        fn create_render_sliver(
            &self,
            controller: &ScrollController,
            axis: Axis,
            reverse: bool,
        ) -> Box<dyn RenderSliver> {
            Box::new(OpenPaintRenderer(
                self.0.create_render_sliver(controller, axis, reverse),
            ))
        }
    }
    impl RenderSliver for OpenPaintRenderer {
        fn perform_layout(&mut self, constraints: SliverConstraints) -> SliverLayout {
            let mut layout = self.0.perform_layout(constraints);
            layout.geometry.max_paint_extent = f32::INFINITY;
            layout
        }
    }

    let built = Rc::new(Cell::new(0));
    let rows = SliverFixedExtentList::new(64, 100., {
        let built = built.clone();
        move |_| {
            built.set(built.get() + 1);
            incular_widgets::SizedBox::new().height(100.)
        }
    });
    let decorated = DecoratedSliver::new(native_decoration(), OpenPaintExtent(rows));
    let controller = ScrollController::new();
    let size = Size::new(300., 100.);
    let mut tree = mounted(decorated, Axis::Vertical, false, controller.clone(), size);
    assert_eq!(
        border_rects(&tree.paint()),
        [Rect::from_origin_size(
            Offset::new(0.5, 0.5),
            Size::new(299., 349.)
        )]
    );
    controller.jump_to(200.);
    tree.layout(Constraints::tight(size)).unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    assert_eq!(
        border_rects(&tree.paint()),
        [Rect::from_origin_size(
            Offset::new(0.5, -199.5),
            Size::new(299., 549.)
        )]
    );
    assert!(
        built.get() < 16,
        "the paint box must not materialize off-cache rows"
    );
}

#[test]
fn a_public_uncounted_sliver_list_paints_its_border_only_through_the_cache() {
    use incular_widgets::{SizedBox, SliverList};
    use std::{cell::RefCell, rc::Rc};

    for total in [None, Some(4)] {
        let calls = Rc::new(RefCell::new(Vec::new()));
        let rows = SliverList::builder_unbounded({
            let calls = calls.clone();
            move |index| {
                calls.borrow_mut().push(index);
                total
                    .is_none_or(|total| index < total)
                    .then(|| SizedBox::new().height(100.))
            }
        });
        let controller = ScrollController::new();
        let size = Size::new(300., 100.);
        let mut tree = mounted(
            DecoratedSliver::new(
                Decoration {
                    border: Some(incular_rendering::Border::new(1., Color::BLACK)),
                    ..Decoration::default()
                },
                rows,
            ),
            Axis::Vertical,
            false,
            controller.clone(),
            size,
        );
        assert_eq!(
            border_rects_with_color(&tree.paint(), Color::BLACK),
            [Rect::from_origin_size(
                Offset::new(0.5, 0.5),
                Size::new(299., 349.)
            )]
        );

        assert_eq!(controller.metrics().max_scroll_extent, f32::INFINITY);
        assert!(controller.jump_to(200.));
        tree.layout(Constraints::tight(size)).unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        let outlined_height = if total.is_none() { 549. } else { 399. };
        assert_eq!(
            border_rects_with_color(&tree.paint(), Color::BLACK),
            [Rect::from_origin_size(
                Offset::new(0.5, -199.5),
                Size::new(299., outlined_height)
            )]
        );
        assert!(calls.borrow().len() < 16);
        if total.is_some() {
            assert!(calls.borrow().contains(&4));
            assert_eq!(controller.metrics().max_scroll_extent, 300.);
        } else {
            assert_eq!(controller.metrics().max_scroll_extent, f32::INFINITY);
        }
    }
}

#[test]
fn constrained_cross_axis_sets_the_child_and_decoration_size_in_both_wrapper_orders() {
    use incular_widgets::{SizedBox, SliverConstrainedCrossAxis};
    for axis in [Axis::Vertical, Axis::Horizontal] {
        for constraint_inside in [true, false] {
            let key = GlobalKey::new();
            let leaf = Widget::from(SizedBox::new().width(100.).height(100.)).with_key(key);
            let child = SliverToBoxAdapter::new(leaf);
            let sliver: Box<dyn Sliver> = if constraint_inside {
                Box::new(DecoratedSliver::new(
                    native_decoration(),
                    SliverConstrainedCrossAxis::new(120., child),
                ))
            } else {
                Box::new(SliverConstrainedCrossAxis::new(
                    120.,
                    DecoratedSliver::new(native_decoration(), child),
                ))
            };
            let size = Size::new(300., 300.);
            let scene = Directionality::new(
                TextDirection::Ltr,
                CustomScrollView::new(vec![sliver]).scroll_direction(axis),
            );
            let mut tree = WidgetTree::new();
            tree.mount(scene.into()).unwrap();
            tree.layout(Constraints::tight(size)).unwrap();
            tree.update_compositor(Instant::now()).unwrap();
            let child = tree.element_with_key(&key.into()).unwrap();
            let expected = if axis.is_vertical() {
                Size::new(120., 100.)
            } else {
                Size::new(100., 120.)
            };
            assert_eq!(
                tree.element_bounds(child).unwrap(),
                Rect::from_origin_size(Offset::ZERO, expected)
            );
            assert_eq!(
                border_rects(&tree.paint()),
                [Rect::from_origin_size(
                    Offset::new(0.5, 0.5),
                    Size::new(expected.width - 1., expected.height - 1.)
                )],
                "{axis:?}, constraint_inside={constraint_inside}"
            );
        }
    }
}
